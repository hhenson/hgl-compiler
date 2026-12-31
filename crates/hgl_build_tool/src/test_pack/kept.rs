//! The runtime library that the build packs for the steps that compile with
//! the SDK (#4138). Where a build has one, the launcher unpacks it for its own
//! step and starts again with the variable by which `hgl` finds it. A build
//! without one, as of an older recipe, leaves the variable unset, and `hgl`
//! builds the library in the cache of the step.

use std::env;
use std::fs;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use super::checked;
use crate::Result;

/// What the step `kept-runtime` of `recipe.toml` makes, beside this launcher.
const ARCHIVE: &str = "artifacts/kept-runtime/kept-runtime.tar";

/// The variable that names the kept libraries to `hgl`.
const LIBRARIES: &str = "HGL_NATIVE_LIBRARIES";

/// The file by which `hgl` leaves a directory of libraries as it is.
const READ_ONLY: &str = ".read-only";

/// Start this command again with the packed library, or return where there is
/// none for it. Only a command that has the SDK needs one.
pub(super) fn start(root: &Path) -> Result<()> {
    let given = |name| env::var_os(name).is_some_and(|value| !value.is_empty());
    if !given("HGL_HGRAPH_SDK") || env::var_os(LIBRARIES).is_some() {
        return Ok(());
    }
    // The library is part of what the flags compile, the sanitizers too.
    if given("HGL_CPP_FLAGS") {
        println!("No packed runtime library has these C++ flags: hgl builds its own");
        return Ok(());
    }
    let libraries = match unpack(root) {
        Ok(Some(libraries)) => libraries,
        Ok(None) => {
            println!("The build packed no runtime library: hgl builds its own");
            return Ok(());
        }
        Err(error) => {
            println!("The packed runtime library is not used: {error}");
            return Ok(());
        }
    };
    println!("The build packed a runtime library: hgl takes it where its key is the same");
    Err(Command::new(env::current_exe()?)
        .args(env::args_os().skip(1))
        .env(LIBRARIES, libraries)
        .exec()
        .into())
}

/// Unpack the library into a new directory of this step.
fn unpack(root: &Path) -> Result<Option<PathBuf>> {
    let archive = root.join(ARCHIVE);
    if !archive.is_file() {
        return Ok(None);
    }
    let directory = tempfile::Builder::new()
        .prefix("kept-runtime-")
        .tempdir_in(root)?;
    checked(
        Command::new("tar")
            .arg("-xf")
            .arg(archive)
            .arg("-C")
            .arg(directory.path()),
    )?;
    fs::write(directory.path().join("libraries").join(READ_ONLY), "")?;
    Ok(Some(directory.keep().join("libraries")))
}

/// The key of a library holds the compiler and the flags. So the build makes it
/// with those of each plain step on its platform, or no step would take it.
#[test]
fn the_library_is_packed_with_the_settings_of_the_steps_that_take_it() {
    let build: toml::Value = toml::from_str(include_str!("../../../../recipe.toml")).unwrap();
    let tests: toml::Value = toml::from_str(include_str!("../../../../tests.toml")).unwrap();
    let steps = |plan: &toml::Value| plan["step"].as_array().unwrap().clone();
    let name = |step: &toml::Value| step["name"].as_str().unwrap().to_owned();
    let made = steps(&build)
        .into_iter()
        .find(|step| name(step) == "kept-runtime")
        .expect("the step kept-runtime");
    let artifact = made["artifacts"][0].as_str().unwrap();
    let file = artifact.strip_prefix("$HGL_AI_BUILD_DIR/").unwrap();
    assert_eq!(format!("artifacts/{}/{file}", name(&made)), ARCHIVE);
    // Each build with test programs has the library, whatever it changed.
    assert!(made.get("paths").is_none(), "kept-runtime has `paths`");
    let programs = steps(&build)
        .into_iter()
        .find(|step| name(step) == "test-programs")
        .expect("the step test-programs");
    assert_eq!(made.get("on"), programs.get("on"), "kept-runtime");
    let mut taken = 0;
    for step in steps(&tests) {
        let Some(env) = step.get("env").and_then(toml::Value::as_table) else {
            continue;
        };
        // The launcher sets this one, and only where the build has the library.
        assert!(!env.contains_key(LIBRARIES), "{}", name(&step));
        let plain = env.get("HGL_CPP_FLAGS").and_then(toml::Value::as_str) == Some("");
        if !plain || step["platforms"] != made["platforms"] {
            continue;
        }
        for (variable, value) in made["env"].as_table().unwrap() {
            assert_eq!(
                env.get(variable),
                Some(value),
                "{}: {variable}",
                name(&step)
            );
        }
        assert!(made["env"].get("CXX").is_some());
        taken += 1;
    }
    assert!(taken > 0, "no step takes the packed library");
}
