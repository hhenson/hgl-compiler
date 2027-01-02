//! Making what a toolchain keeps in the cache: the runtime library, the
//! description of a build, and the precompiled header
//! ([`Toolchain::prepare`]).

use std::fs;
use std::path::{Path, PathBuf};

use hgl_driver::target::Optimisation;
use hgl_stamp_and_path::Stamp;

use super::choice::{DEPS, SDK};
use super::cmake::{
    CONFINED, PROBE, cmake_command, cmake_ninja, description_of, missing_package, probe_target, run,
};
use super::compiler::optimisation_flag;
use super::description::{
    BASE_DESCRIPTION, DESCRIPTION, Description, cached_description, local_regular_file,
    read_cached_description,
};
use super::entry::{mark_toolchain, toolchain_directory};
use super::identity::{HGRAPH_COMMIT, HGRAPH_TAG};
use super::library;
use super::toolchain::Toolchain;
use crate::hgraph::build::{Interrupt, lock, native_command, quoted, write_if_changed, write_text};
use crate::hgraph::timing;

/// Written only after installation and configuration have succeeded.
pub(super) const RUNTIME_DIGEST: &str = "runtime.digest";

fn runtime_ready(directory: &Path) -> bool {
    let path = directory.join(RUNTIME_DIGEST);
    local_regular_file(&path)
        && fs::read_to_string(path).is_ok_and(|expected| {
            hgl_driver::digest::tree_digest(&directory.join("runtime"))
                .is_ok_and(|actual| actual == expected)
        })
}

/// A linked optimisation directory belongs to its target, not this entry.
fn local_directory(path: &Path) -> Result<bool, String> {
    match path.symlink_metadata() {
        Ok(metadata) => Ok(metadata.is_dir()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(format!("{}: {error}", path.display())),
    }
}

/// Under the toolchain lock, revoke every local PCH description before
/// replacing its input headers, even if the repair is interrupted.
fn invalidate_descriptions(directory: &Path) -> Result<(), String> {
    let remove = |path: PathBuf| {
        if let Err(error) = fs::remove_file(&path)
            && error.kind() != std::io::ErrorKind::NotFound
        {
            return Err(format!("{} could not be removed: {error}", path.display()));
        }
        Ok(())
    };
    for name in [RUNTIME_DIGEST, BASE_DESCRIPTION, DESCRIPTION] {
        remove(directory.join(name))?;
    }
    for level in [Optimisation::Normal, Optimisation::Full] {
        let path = directory.join(level.name());
        if local_directory(&path)? {
            remove(path.join(DESCRIPTION))?;
        }
    }
    Ok(())
}

impl Toolchain {
    /// `reason`, a configure's failure, said of this toolchain's prefixes
    /// where hgraph's package found no package of a dependency: the prefix
    /// is incomplete. hgraph's own message asks for its package's fetching,
    /// which every configure here turns off ([`CONFINED`]).
    fn incomplete(&self, reason: String) -> String {
        match missing_package(&reason) {
            Some(package) => format!(
                "the dependency prefix {} is incomplete: it holds no CMake package of {package}, \
                 which hgraph's package needs",
                self.hgraph.deps.display()
            ),
            None => reason,
        }
    }

    /// The description of this toolchain, made under `cache` the first
    /// time it is asked for and read from there after (see the head of
    /// this file). `jobs` is how many jobs a build may run at once, as
    /// `ninja -j` takes it; `None` for the build's own choice.
    pub(in crate::hgraph) fn prepare(
        &self,
        cache: &Path,
        key: &str,
        jobs: Option<&str>,
        interrupt: &Interrupt,
    ) -> Result<Description, String> {
        if !hgl_hgraph::runtime::available() {
            return Err(
                "this hgl was built without the C++ runtime library: `runtime/hgraph` was not in \
                 its source tree"
                    .to_string(),
            );
        }
        // The phase holds the wait for another run making the library,
        // and the check that it is made, as well as its build.
        hgl_driver::progress::begin(hgl_driver::progress::Phase::Runtime);
        let directory = toolchain_directory(cache, key);
        fs::create_dir_all(&directory)
            .map_err(|error| format!("{} could not be made: {error}", directory.display()))?;
        // Two runs that both find the toolchain unprepared make it once.
        let held = lock(&directory)?;
        let described = directory.join(if self.no_pch {
            DESCRIPTION
        } else {
            BASE_DESCRIPTION
        });
        if runtime_ready(&directory)
            && let Some(description) = read_cached_description(&described)
        {
            return Ok(description);
        }
        let cmake = which::which("cmake").map_err(|_| {
            "`cmake` is not on the PATH: the hgraph target builds its runtime library with it once \
             for each SDK (https://cmake.org)"
                .to_string()
        })?;
        // A provider's include path can reach this cache before it is ready.
        mark_toolchain(&directory)?;
        let clock = timing::Timing::start();
        invalidate_descriptions(&directory)?;
        let kept = library::Kept::of(self, cache);
        let installed = directory.join("runtime");
        let taken = kept.as_ref().is_some_and(|kept| kept.take(&installed));
        let runtime = if taken {
            self.check_runtime_sdk()?;
            installed
        } else {
            let movable = kept.is_some();
            let built = self.build_runtime(&cmake, &directory, jobs, movable, &held, interrupt)?;
            // An input that changed meanwhile would leave the library under
            // the key of another, for every run to take.
            if let Some(kept) = &kept
                && library::Kept::of(self, cache).as_ref() == Some(kept)
                && let Err(reason) = kept.keep(&built)
            {
                eprintln!("hgl: the runtime library is not kept for other runs: {reason}");
            }
            built
        };
        if let Some(clock) = clock {
            clock.library(taken);
        }
        let mut description = self.describe(&cmake, &directory, &runtime, &held, interrupt)?;
        if kept.is_some() {
            library::add_run_paths(&mut description.link, &description.libraries);
        }
        write_text(
            &directory.join(RUNTIME_DIGEST),
            &hgl_driver::digest::tree_digest(&runtime)?,
        )?;
        description.save(&described)?;
        Ok(description)
    }

    /// Reads a toolchain that has already been prepared. Its description
    /// is published by an atomic rename after preparation succeeds.
    pub(in crate::hgraph) fn prepared(&self, cache: &Path, key: &str) -> Option<Description> {
        self.prepared_in(&toolchain_directory(cache, key), Optimisation::None)
    }

    /// Reads the settings used to build a cached program.
    pub(in crate::hgraph) fn prepared_program(
        &self,
        cache: &Path,
        key: &str,
        level: Optimisation,
    ) -> Option<Description> {
        if !self.no_pch && level != Optimisation::None {
            return self.prepared_in(&toolchain_directory(cache, key), level);
        }
        let mut description = self.prepared(cache, key)?;
        if level != Optimisation::None {
            *description.compile.first_mut()? = optimisation_flag(level);
        }
        Some(description)
    }

    /// Read the description only if its precompiled header is ready too.
    fn prepared_in(&self, root: &Path, level: Optimisation) -> Option<Description> {
        if !runtime_ready(root) {
            return None;
        }
        let description = if level == Optimisation::None {
            cached_description(root)?
        } else {
            let directory = root.join(level.name());
            if !local_directory(&directory).ok()? {
                return None;
            }
            cached_description(&directory)?
        };
        match &description.header {
            None if self.no_pch => Some(description),
            Some(header) if !self.no_pch => {
                let path = Path::new(header);
                let pch = path.with_extension(self.family.precompiled_extension());
                (path.is_file() && pch.is_file()).then_some(description)
            }
            _ => None,
        }
    }

    /// The flags every CMake configure of this toolchain is given.
    fn configure_flags(&self, directory: &Path) -> Result<Vec<String>, String> {
        let ninja = cmake_ninja(self.ninja()?, directory)?;
        let mut flags = vec![
            "-G".to_string(),
            "Ninja".to_string(),
            format!("-DCMAKE_MAKE_PROGRAM={}", ninja.display()),
            format!("-DCMAKE_CXX_COMPILER={}", self.compiler.display()),
            // The flags are these and no others: CMake would otherwise
            // take `CXXFLAGS` and `LDFLAGS` from the environment, which
            // the toolchain's hash does not hold.
            format!("-DCMAKE_CXX_FLAGS={}", self.flags.join(" ")),
            "-DCMAKE_EXE_LINKER_FLAGS=".to_string(),
            "-DCMAKE_SHARED_LINKER_FLAGS=".to_string(),
            format!("-D{SDK}={}", self.hgraph.sdk.display()),
            format!("-D{DEPS}={}", self.hgraph.deps.display()),
        ];
        flags.extend(CONFINED.iter().map(|flag| flag.to_string()));
        Ok(flags)
    }

    /// An installed driver has no checkout or rustc. Enforce the standalone
    /// project's pins here unless an actual mismatch was accepted (#1775).
    fn check_runtime_sdk(&self) -> Result<(), String> {
        if self.hgraph.tag_mismatch.is_some() {
            return Ok(());
        }
        let path = self.hgraph.sdk.join("hgl-sdk.txt");
        let stamp = Stamp::read(&path).map_err(|error| format!("{}: {error}", path.display()))?;
        stamp.verify(HGRAPH_TAG, HGRAPH_COMMIT, None)
    }

    /// Writes out the runtime library's sources under `directory`, and
    /// configures, builds and installs them; gives the prefix it is
    /// installed under. A `movable` library names no directory of the SDK
    /// or of its dependencies ([`library`]).
    fn build_runtime(
        &self,
        cmake: &Path,
        directory: &Path,
        jobs: Option<&str>,
        movable: bool,
        held: &fs::File,
        interrupt: &Interrupt,
    ) -> Result<PathBuf, String> {
        let source = directory.join("runtime-source");
        let build = directory.join("runtime-build");
        let installed = directory.join("runtime");
        for made in [&source, &build, &installed] {
            if made.exists() {
                fs::remove_dir_all(made)
                    .map_err(|error| format!("{} could not be removed: {error}", made.display()))?;
            }
        }
        for (path, bytes) in hgl_hgraph::runtime::FILES {
            let file = path
                .split('/')
                .fold(source.clone(), |file, part| file.join(part));
            if let Some(parent) = file.parent() {
                fs::create_dir_all(parent)
                    .map_err(|error| format!("{} could not be made: {error}", parent.display()))?;
            }
            fs::write(&file, bytes)
                .map_err(|error| format!("{} could not be written: {error}", file.display()))?;
        }
        self.check_runtime_sdk()?;
        let mut configure = cmake_command(cmake, held)?;
        configure
            .arg("-S")
            .arg(&source)
            .arg("-B")
            .arg(&build)
            .args(self.configure_flags(directory)?)
            .arg(format!("-DCMAKE_BUILD_TYPE={}", self.build_type()))
            // A debug build's runtime library is built for debugging, with
            // the toolchain's `-O0 -g` alone: a Release build's own `-O3
            // -DNDEBUG` would follow them.
            .args(
                self.debug
                    .then(|| {
                        let configuration = self.build_type().to_uppercase();
                        [
                            format!("-DCMAKE_CXX_FLAGS_{configuration}="),
                            format!("-DCMAKE_SHARED_LINKER_FLAGS_{configuration}="),
                        ]
                    })
                    .into_iter()
                    .flatten(),
            )
            .arg(format!("-DCMAKE_INSTALL_PREFIX={}", installed.display()))
            // The library is installed in `lib` on every system, where the
            // description's program finds it.
            .arg("-DCMAKE_INSTALL_LIBDIR=lib")
            .arg("-DBUILD_TESTING=OFF")
            .args(movable.then_some("-DCMAKE_SKIP_INSTALL_RPATH=ON"));
        run(
            "the runtime library's configuration",
            &mut configure,
            interrupt,
        )
        .map_err(|reason| self.incomplete(reason))?;
        let mut built = cmake_command(cmake, held)?;
        built.arg("--build").arg(&build);
        if let Some(jobs) = jobs {
            built.arg("--parallel").arg(jobs);
        }
        let clock = timing::Timing::start();
        let result = run("the runtime library's build", &mut built, interrupt);
        if let Some(clock) = clock {
            clock.ninja(&build.join(".ninja_log"), &[], true);
        }
        result?;
        run(
            "the runtime library's installation",
            cmake_command(cmake, held)?.arg("--install").arg(&build),
            interrupt,
        )?;
        Ok(installed)
    }

    /// Configures this driver's own small CMake project, a program
    /// linked with the runtime library installed under `runtime`, and
    /// reads from CMake's file API how CMake compiles and links it.
    fn describe(
        &self,
        cmake: &Path,
        directory: &Path,
        runtime: &Path,
        held: &fs::File,
        interrupt: &Interrupt,
    ) -> Result<Description, String> {
        let source = directory.join("probe-source");
        let build = directory.join("probe-build");
        if build.exists() {
            fs::remove_dir_all(&build)
                .map_err(|error| format!("{} could not be removed: {error}", build.display()))?;
        }
        write_if_changed(&source.join("CMakeLists.txt"), PROBE)?;
        write_if_changed(&source.join("probe.cpp"), "int main() { return 0; }\n")?;
        // A file under `.cmake/api/v1/query` asks CMake to describe the
        // build; an empty one named `codemodel-v2` asks for the targets.
        write_if_changed(&build.join(".cmake/api/v1/query/codemodel-v2"), "")?;
        let mut configure = cmake_command(cmake, held)?;
        configure
            .arg("-S")
            .arg(&source)
            .arg("-B")
            .arg(&build)
            .args(self.configure_flags(directory)?)
            // The runtime library's build type, so that where a package
            // imports a library of each configuration the program links
            // the one the runtime library does; and none of its flags, so
            // that a generated unit is compiled with the toolchain's alone.
            .arg(format!("-DCMAKE_BUILD_TYPE={}", self.build_type()))
            .arg(format!(
                "-DCMAKE_CXX_FLAGS_{}=",
                self.build_type().to_uppercase()
            ))
            .arg(format!(
                "-DCMAKE_EXE_LINKER_FLAGS_{}=",
                self.build_type().to_uppercase()
            ))
            .arg(format!("-DHGL_RUNTIME={}", runtime.display()));
        run(
            "the description of a build against the SDK",
            &mut configure,
            interrupt,
        )
        .map_err(|reason| self.incomplete(reason))?;
        let target = probe_target(&build.join(".cmake/api/v1/reply"))?;
        let mut description = description_of(&target, self.family, &self.compiler)?;
        description.compile.extend(
            self.family
                .section_flags(self.debug)
                .iter()
                .map(|flag| flag.to_string()),
        );
        description
            .link
            .extend(self.family.link_flags(self.lld.is_some(), self.debug));
        description.libraries = [
            runtime.join("lib"),
            self.hgraph.sdk.join("lib"),
            self.hgraph.deps.join("lib"),
        ]
        .iter()
        .map(|directory| directory.display().to_string())
        .collect();
        // Put defaults before CMake's flags, which include the expert overrides.
        description.compile.splice(
            ..0,
            [
                optimisation_flag(Optimisation::None),
                "-ffp-contract=off".to_string(),
            ],
        );
        Ok(description)
    }

    /// Selects the generated program's flags and the matching runtime header.
    /// The SDK description and linked runtime library are shared across levels.
    pub(in crate::hgraph) fn optimised_description(
        &self,
        cache: &Path,
        key: &str,
        mut description: Description,
        level: Optimisation,
        interrupt: &Interrupt,
    ) -> Result<Description, String> {
        if level != Optimisation::None {
            let flag = description.compile.first_mut().ok_or_else(|| {
                "the cached C++ toolchain description has no optimisation setting".to_string()
            })?;
            *flag = optimisation_flag(level);
        }
        if self.no_pch {
            return Ok(description);
        }
        let root = toolchain_directory(cache, key);
        // Serialize every PCH publication with runtime repair.
        let held = lock(&root)?;
        let mut directory = root.clone();
        if level != Optimisation::None {
            directory.push(level.name());
            if let Err(error) = fs::create_dir(&directory)
                && (error.kind() != std::io::ErrorKind::AlreadyExists
                    || !local_directory(&directory)?)
            {
                return Err(format!(
                    "{} could not be made: {error}",
                    directory.display()
                ));
            }
        }
        if let Some(cached) = self.prepared_in(&root, level) {
            return Ok(cached);
        }
        description.header = self.precompile(&directory, &description, &held, interrupt)?;
        description.save(&directory.join(DESCRIPTION))?;
        Ok(description)
    }

    /// Precompiles the runtime library's header with `description`'s
    /// flags, and gives the header units are compiled with: the compiler
    /// takes the precompiled form beside it in its place, `hgl_pch.h.gch`
    /// for GCC and `hgl_pch.h.pch` for clang.
    fn precompile(
        &self,
        directory: &Path,
        description: &Description,
        held: &fs::File,
        interrupt: &Interrupt,
    ) -> Result<Option<String>, String> {
        if self.no_pch {
            return Ok(None);
        }
        let header = directory.join("pch").join("hgl_pch.h");
        write_if_changed(
            &header,
            &format!("#include <{}>\n", hgl_hgraph::runtime::HEADER),
        )?;
        // The flags are as the shell reads them, as `ninja` gives them
        // to the shell for every unit: the header is compiled by the
        // shell too, so that it reads them the same.
        let command = format!(
            "{} {} -x c++-header {} -o {}",
            description.compiler,
            description.compile.join(" "),
            quoted(&header.display().to_string()),
            quoted(
                &header
                    .with_extension(self.family.precompiled_extension())
                    .display()
                    .to_string()
            )
        );
        let mut shell = native_command(Path::new("/bin/sh"), held)?;
        shell.arg("-c").arg(command);
        let clock = timing::Timing::start();
        let result = run("the precompiled header", &mut shell, interrupt);
        if let Some(clock) = clock {
            clock.header();
        }
        result?;
        Ok(Some(header.display().to_string()))
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::Path;

    use super::super::choice::Build;
    use super::super::compiler::Family;
    use super::super::fixtures::{install_fixture, release, toolchain};
    use super::{CONFINED, HGRAPH_COMMIT, HGRAPH_TAG};

    #[cfg(unix)]
    #[test]
    fn runtime_repair_leaves_linked_level_descriptions_alone() {
        let root = tempfile::tempdir().unwrap();
        let saved = tempfile::tempdir().unwrap();
        let copy = saved.path().join(super::DESCRIPTION);
        fs::write(&copy, "saved").unwrap();
        let normal = root.path().join("normal");
        std::os::unix::fs::symlink(saved.path(), &normal).unwrap();
        let full = root.path().join("full");
        fs::create_dir(&full).unwrap();
        fs::write(full.join(super::DESCRIPTION), "stale").unwrap();
        super::invalidate_descriptions(root.path()).unwrap();
        assert_eq!(fs::read_to_string(copy).unwrap(), "saved");
        assert!(!full.join(super::DESCRIPTION).exists());
        assert!(!super::local_directory(&normal).unwrap());
    }

    #[test]
    fn the_header_choice_keys_the_toolchain_and_controls_readiness() {
        for family in [Family::Gcc, Family::AppleClang] {
            let cache = tempfile::tempdir().unwrap();
            let root = cache.path();
            let mut normal = toolchain(root, Build::Optimised, false);
            normal.family = family;
            let mut plain = normal.clone();
            plain.no_pch = true;
            assert_ne!(normal.key(), plain.key());

            let key = plain.key();
            let directory = root.join("toolchains").join(&key);
            fs::create_dir_all(&directory).unwrap();
            install_fixture(&directory);
            let described = directory.join(super::DESCRIPTION);
            let mut json = serde_json::json!({
                "family": family.word(), "compiler": "c++",
                "compile": [], "link": [], "libraries": [],
            });
            // Missing data is not an intentional request to omit the header.
            fs::write(&described, json.to_string()).unwrap();
            assert!(plain.prepared(root, &key).is_none());
            json["header"] = serde_json::Value::Null;
            fs::write(&described, json.to_string()).unwrap();
            let description = plain.prepared(root, &key).unwrap();
            assert!(normal.prepared(root, &key).is_none());
            let held = super::lock(&directory).unwrap();
            let interrupt = super::Interrupt::default();
            assert_eq!(
                plain
                    .precompile(&directory, &description, &held, &interrupt)
                    .unwrap(),
                None
            );
            assert!(!directory.join("pch").exists());

            let header = directory.join("hgl_pch.h");
            json["header"] = serde_json::json!(header);
            fs::write(&described, json.to_string()).unwrap();
            fs::write(&header, "").unwrap();
            assert!(normal.prepared(root, &key).is_none());
            fs::write(header.with_extension(family.precompiled_extension()), "").unwrap();
            assert!(normal.prepared(root, &key).is_some());
            assert!(plain.prepared(root, &key).is_none());
            let optimised = directory.join("normal");
            fs::create_dir(&optimised).unwrap();
            fs::rename(&described, optimised.join(super::DESCRIPTION)).unwrap();
            assert!(normal.prepared(root, &key).is_none());
            assert!(
                normal
                    .prepared_program(root, &key, super::Optimisation::Normal)
                    .is_some()
            );
            fs::remove_file(&header).unwrap();
            assert!(
                normal
                    .prepared_program(root, &key, super::Optimisation::Normal)
                    .is_none()
            );
        }
    }

    #[test]
    fn a_dependency_prefix_lacking_a_package_is_said_to_be_incomplete() {
        let printed = "CMake Error at .../HgraphFetchDependencies.cmake:36 (message):\n  \
                       Missing spdlog; install its CMake package or enable\n  \
                       HGRAPH_FETCH_MISSING_DEPENDENCIES\n";
        assert_eq!(super::missing_package(printed), Some("spdlog"));
        assert_eq!(super::missing_package("-- Configuring done"), None);
        let said = toolchain(Path::new("libexec"), Build::Optimised, false).incomplete(format!(
            "the runtime library's configuration failed:\n{printed}"
        ));
        assert_eq!(
            said,
            format!(
                "the dependency prefix {} is incomplete: it holds no CMake package of spdlog, \
                 which hgraph's package needs",
                Path::new("libexec").join("hgraph-deps").display()
            )
        );
    }

    #[test]
    fn a_configure_takes_the_build_type_of_the_libraries_it_links() {
        let libexec = Path::new("libexec");
        assert_eq!(toolchain(libexec, Build::Debug, true).build_type(), "Debug");
        // A debug build that links the optimised libraries picks what a
        // package imports as they were built against.
        assert_eq!(
            toolchain(libexec, Build::Optimised, true).build_type(),
            "Release"
        );
        assert_eq!(
            toolchain(libexec, Build::Optimised, false).build_type(),
            "Release"
        );
    }

    #[test]
    fn runtime_checks_the_stamp_again_unless_a_mismatch_was_accepted() {
        let bundle = release(None);
        let mut tool = toolchain(&bundle.path().join("libexec"), Build::Optimised, false);
        let path = tool.hgraph.sdk.join("hgl-sdk.txt");
        let pins = format!("tag={HGRAPH_TAG}\ncommit={HGRAPH_COMMIT}\narrow=off\n");
        fs::write(&path, &pins).unwrap();
        tool.check_runtime_sdk().unwrap();
        fs::write(&path, pins.replace("off", "on")).unwrap();
        assert!(tool.check_runtime_sdk().is_err());
        fs::write(&path, pins.replace(HGRAPH_COMMIT, "other")).unwrap();
        assert!(tool.check_runtime_sdk().is_err());
        tool.hgraph.tag_mismatch = Some("allowed".into());
        tool.check_runtime_sdk().unwrap();
    }

    #[test]
    fn every_configure_finds_packages_in_the_two_prefixes_alone() {
        let libexec = Path::new("libexec");
        let directory = tempfile::tempdir().unwrap();
        for (build, debug) in [
            (Build::Debug, true),
            (Build::Optimised, true),
            (Build::Optimised, false),
        ] {
            let flags = toolchain(libexec, build, debug)
                .configure_flags(directory.path())
                .unwrap();
            assert!(
                CONFINED
                    .iter()
                    .all(|flag| flags.iter().any(|given| given == flag)),
                "{flags:?}"
            );
        }
    }
}
