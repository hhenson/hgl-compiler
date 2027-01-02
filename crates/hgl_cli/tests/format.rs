//! Runs `hgl format` the way a user would.

mod common;
// Only its reader is used here; without this, the rest would be a warning.
#[allow(dead_code)]
#[path = "common/markdown.rs"]
mod markdown;

use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use common::{PROGRESS, copy_directory, hgl, scratch, text, workspace, write};
use markdown::read_text;

const UGLY: &str = "module m\nconst fn f( a:i64 )->i64 {\nreturn a+1\n}\n";
const NEAT: &str = "module m\nconst fn f(a: i64) -> i64 {\n    return a + 1\n}\n";
const BROKEN: &str = "module m\nconst fn f( => 1\n";

/// Runs `hgl format --stdin` with `arguments` on `input`.
fn piped(arguments: &[&str], input: &str) -> Output {
    let mut child = Command::new(hgl_test_paths::path!("CARGO_BIN_EXE_hgl"))
        .args(["format", "--stdin"])
        .args(arguments)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("the hgl binary runs");
    let mut stdin = child.stdin.take().expect("a pipe");
    stdin.write_all(input.as_bytes()).expect("hgl reads it");
    // Dropped, the pipe closes, and the input ends.
    drop(stdin);
    child.wait_with_output().expect("hgl ends")
}

#[test]
fn files_are_formatted_in_place_and_a_rejected_one_is_not_touched() {
    let directory = scratch("in_place");
    let ugly = write(&directory, "ugly.hgl", UGLY);
    let neat = write(&directory, "in/neat.hgl", NEAT);
    let broken = write(&directory, "broken.hgl", BROKEN);
    let root = directory.display().to_string();

    let output = hgl(&["format", &root]);
    assert_eq!(output.status.code(), Some(1), "the syntax error");
    assert_eq!(text(&output.stdout), format!("{ugly}\n"));
    assert!(text(&output.stderr).contains("broken.hgl"));
    assert_eq!(fs::read_to_string(&ugly).unwrap(), NEAT);
    assert_eq!(fs::read_to_string(&neat).unwrap(), NEAT);
    assert_eq!(fs::read_to_string(&broken).unwrap(), BROKEN);

    let output = hgl(&["format", &ugly, &neat]);
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(text(&output.stdout), "", "nothing changes");
}

#[test]
fn check_names_the_files_and_writes_nothing() {
    let directory = scratch("check");
    let ugly = write(&directory, "ugly.hgl", UGLY);
    let neat = write(&directory, "neat.hgl", NEAT);
    let broken = write(&directory, "broken.hgl", BROKEN);

    let output = hgl(&["format", "--check", &ugly, &neat]);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(
        text(&output.stdout),
        format!("would change: {ugly}\n1 file would change, 1 has the layout\n")
    );
    assert_eq!(fs::read_to_string(&ugly).unwrap(), UGLY);

    assert_eq!(hgl(&["format", "--check", &neat]).status.code(), Some(0));
    assert_eq!(hgl(&["format", "--check", &broken]).status.code(), Some(1));
}

#[test]
fn standard_input_goes_to_standard_output() {
    let output = piped(&["--width", "80"], UGLY);
    assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
    assert_eq!(text(&output.stdout), NEAT);

    // The width breaks a line, and joins it again.
    let long = "module m\nconst A: list<i64> = [100000, 200000, 300000]\n";
    let broken = "module m\nconst A: list<i64> = [\n    100000, 200000, 300000\n]\n";
    assert_eq!(text(&piped(&["--width", "40"], long).stdout), broken);
    assert_eq!(text(&piped(&[], broken).stdout), long);

    // What has the layout is written all the same.
    assert_eq!(text(&piped(&[], NEAT).stdout), NEAT);

    let output = piped(&["--name", "given.hgl"], BROKEN);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(text(&output.stdout), "");
    assert!(text(&output.stderr).contains("given.hgl"));

    let output = piped(&["--check"], UGLY);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(text(&output.stdout), "");
    assert_eq!(piped(&["--check"], NEAT).status.code(), Some(0));
}

#[test]
fn arguments_that_do_not_fit_are_refused() {
    for arguments in [
        &["format", "--name", "a.hgl", "b.hgl"][..],
        &["format", "--stdin", "b.hgl"],
        &["format", "--width", "39", "b.hgl"],
        &["format", "--width", "401", "b.hgl"],
        &["format", "no/such/file.hgl"],
    ] {
        assert_eq!(hgl(arguments).status.code(), Some(2), "{arguments:?}");
    }
}

/// Runs `hgl format` with `arguments` in `directory`, and expects `status`.
fn inside(directory: &Path, arguments: &[&str], status: i32) -> Output {
    let output = Command::new(hgl_test_paths::path!("CARGO_BIN_EXE_hgl"))
        .current_dir(directory)
        .arg("format")
        .args(arguments)
        .stdin(Stdio::null())
        .output()
        .expect("the hgl binary runs");
    assert_eq!(output.status.code(), Some(status), "{output:?}");
    output
}

const LONG: &str = "module m\nconst A: list<i64> = [100000, 200000, 300000]\n";
const SHORT: &str = "module m\nconst A: list<i64> = [\n    100000, 200000, 300000\n]\n";

#[test]
fn with_no_path_the_projects_sources_and_tests_are_formatted_to_its_width() {
    let directory = scratch("project");
    let manifest = "source = ['src']\ntests = ['cases']\n[format]\nwidth = 40\n";
    write(&directory, "hgl.toml", manifest);
    let source = write(&directory, "src/a.hgl", LONG);
    let case = write(&directory, "cases/b.hgl", LONG);
    let other = write(&directory, "other/c.hgl", LONG);

    // Found from a directory below the manifest too.
    let output = inside(&directory.join("other"), &["--check"], 1);
    assert!(text(&output.stdout).contains("2 files would change, 0 have the layout"));
    inside(&directory, &[], 0);
    assert_eq!(fs::read_to_string(&source).unwrap(), SHORT);
    assert_eq!(fs::read_to_string(&case).unwrap(), SHORT);
    assert_eq!(fs::read_to_string(&other).unwrap(), LONG, "no root has it");

    // `--width` replaces the setting for one run.
    inside(&directory, &["--width", "120"], 0);
    assert_eq!(fs::read_to_string(&source).unwrap(), LONG);
}

/// A library's directory may be inside a source root (LIB-7). `units` is one
/// that only the library `curves` names, and `probe` one for the tests.
#[test]
fn with_no_path_a_library_inside_the_project_is_left_as_it_is() {
    let directory = scratch("nested_library");
    let manifest = "source = ['.']\n[dependencies]\ncurves = { path = 'curves' }\n\
                    [test-dependencies]\nprobe = { path = 'probe' }\n";
    write(&directory, "hgl.toml", manifest);
    let library = |name: &str, more: &str| {
        let manifest = format!("source = ['hgl']\n[library]\nname = '{name}'\n{more}");
        write(&directory, &format!("{name}/hgl.toml"), &manifest);
        write(&directory, &format!("{name}/hgl/a.hgl"), UGLY)
    };
    let libraries = [
        library("curves", "[dependencies]\nunits = { path = '../units' }\n"),
        library("units", ""),
        library("probe", ""),
    ];
    let own = write(&directory, "own.hgl", UGLY);
    // A manifest alone makes no library of the project.
    write(&directory, "part/hgl.toml", "");
    let part = write(&directory, "part/b.hgl", UGLY);

    let output = inside(&directory, &["--check"], 1);
    let listed = text(&output.stdout);
    assert!(
        listed.ends_with("2 files would change, 0 have the layout\n"),
        "{listed}"
    );
    inside(&directory, &[], 0);
    assert_eq!(fs::read_to_string(&own).unwrap(), NEAT);
    assert_eq!(fs::read_to_string(&part).unwrap(), NEAT);
    for file in &libraries {
        assert_eq!(fs::read_to_string(file).unwrap(), UGLY, "{file}");
    }

    // A library is formatted as the project it is in its own directory, also
    // where it uses the one around it, and where its path is given.
    write(
        &directory,
        "units/hgl.toml",
        "source = ['hgl']\n[dependencies]\nouter = { path = '..' }\n",
    );
    inside(&directory.join("units"), &[], 0);
    assert_eq!(fs::read_to_string(&libraries[1]).unwrap(), NEAT);
    inside(&directory, &["curves"], 0);
    assert_eq!(fs::read_to_string(&libraries[0]).unwrap(), NEAT);
}

/// A library is not entered, so no link in it fails the command or leads to a
/// file. A file that the project reaches itself is formatted all the same.
#[cfg(unix)]
#[test]
fn with_no_path_no_link_in_a_library_is_followed() {
    use std::os::unix::fs::symlink;

    let directory = scratch("library_links");
    let project = directory.join("project");
    let manifest = "source = ['.']\n[dependencies]\ncurves = { path = 'curves' }\n";
    write(&project, "hgl.toml", manifest);
    write(&project, "curves/hgl.toml", "source = ['hgl']\n");
    let library = write(&project, "curves/hgl/a.hgl", UGLY);
    let outside = write(&directory, "outside/b.hgl", UGLY);
    let shared = write(&project, "shared/c.hgl", UGLY);
    symlink(&project, project.join("curves/loop")).unwrap();
    symlink(directory.join("outside"), project.join("curves/outside")).unwrap();
    symlink(project.join("shared"), project.join("curves/shared")).unwrap();
    // Links of the project's own into the library.
    symlink(&library, project.join("a.hgl")).unwrap();
    symlink(project.join("curves/hgl"), project.join("linked")).unwrap();
    // And those that lead on through a link in the library: out of the
    // project, to a directory below, to a file, back up and to no end.
    write(&directory, "outside/below/d.hgl", UGLY);
    symlink(&outside, project.join("curves/b.hgl")).unwrap();
    symlink("endless", project.join("curves/endless")).unwrap();
    for (name, target) in [
        ("out", "curves/outside"),
        ("below", "curves/outside/below"),
        ("b.hgl", "curves/b.hgl"),
        ("up", "curves/loop"),
        ("endless", "curves/endless"),
    ] {
        symlink(target, project.join(name)).unwrap();
    }

    let output = inside(&project, &["--check"], 1);
    let listed = text(&output.stdout);
    assert!(
        listed.ends_with("1 file would change, 0 have the layout\n"),
        "{listed}"
    );
    inside(&project, &[], 0);
    assert_eq!(fs::read_to_string(&shared).unwrap(), NEAT);
    assert_eq!(fs::read_to_string(&library).unwrap(), UGLY);
    assert_eq!(fs::read_to_string(&outside).unwrap(), UGLY);

    // LIB-6: a root that the manifest names has to resolve all the same.
    write(
        &project,
        "hgl.toml",
        &manifest.replace("['.']", "['endless']"),
    );
    let output = inside(&project, &["--check"], 2);
    let errors = text(&output.stderr);
    assert!(errors.contains("cannot resolve"), "{errors}");
}

/// A directory of a library that may not be searched fails nothing either: a
/// link of the project's own that leads into it, or through it, is left out.
#[cfg(unix)]
#[test]
fn with_no_path_a_link_into_an_unreadable_directory_of_a_library_is_left_out() {
    use std::os::unix::fs::{PermissionsExt, symlink};

    let directory = scratch("unreadable_directory");
    let manifest = "source = ['.']\n[dependencies]\ncurves = { path = 'curves' }\n";
    write(&directory, "hgl.toml", manifest);
    write(&directory, "curves/hgl.toml", "source = ['.']\n");
    let library = write(&directory, "curves/closed/a.hgl", UGLY);
    write(&directory, "curves/closed/below/b.hgl", UGLY);
    let own = write(&directory, "own.hgl", UGLY);
    for (name, target) in [
        ("a.hgl", "curves/closed/a.hgl"),
        ("below", "curves/closed/below"),
        ("back", "curves/closed/../hgl.toml"),
    ] {
        symlink(target, directory.join(name)).unwrap();
    }
    let closed = directory.join("curves/closed");
    let set = |mode| fs::set_permissions(&closed, fs::Permissions::from_mode(mode)).unwrap();
    set(0o000);
    let output = Command::new(hgl_test_paths::path!("CARGO_BIN_EXE_hgl"))
        .current_dir(&directory)
        .arg("format")
        .stdin(Stdio::null())
        .output()
        .expect("the hgl binary runs");
    // Before any assertion, so that the next run can clear the directory.
    set(0o755);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert_eq!(fs::read_to_string(&own).unwrap(), NEAT);
    assert_eq!(fs::read_to_string(&library).unwrap(), UGLY);
}

/// A link that the system cannot follow is a fault of the project, also where
/// its text names a library: `plain` is a file and has no `..`.
#[cfg(unix)]
#[test]
fn with_no_path_a_wrong_link_towards_a_library_is_reported() {
    let directory = scratch("wrong_link");
    let manifest = "source = ['.']\n[dependencies]\ncurves = { path = 'curves' }\n";
    write(&directory, "hgl.toml", manifest);
    write(&directory, "curves/hgl.toml", "source = ['.']\n");
    write(&directory, "plain", "");
    let own = write(&directory, "a.hgl", UGLY);
    std::os::unix::fs::symlink("plain/../curves", directory.join("bad")).unwrap();
    let output = inside(&directory, &[], 2);
    let errors = text(&output.stderr);
    assert!(errors.contains("bad"), "{errors}");
    assert_eq!(fs::read_to_string(&own).unwrap(), UGLY);
}

/// A root with no file but a library's has nothing to format, and is no
/// mistaken one.
#[test]
fn with_no_path_a_root_may_hold_a_library_alone() {
    let directory = scratch("library_alone");
    let library = write(&directory, "curves/a.hgl", UGLY);
    write(&directory, "curves/hgl.toml", "source = ['.']\n");
    for source in [".", "curves"] {
        let manifest =
            format!("source = ['{source}']\n[dependencies]\ncurves = {{ path = 'curves' }}\n");
        write(&directory, "hgl.toml", &manifest);
        let output = inside(&directory, &["--check"], 0);
        let listed = text(&output.stdout);
        assert_eq!(listed, "0 files would change, 0 have the layout\n");
        inside(&directory, &[], 0);
        assert_eq!(fs::read_to_string(&library).unwrap(), UGLY);
    }
}

/// LIB-9: the project's `path` for `rates` decides, so the directory that
/// `curves` names for it is no library's.
#[test]
fn with_no_path_a_directory_the_project_overrides_is_its_own() {
    let directory = scratch("overridden");
    let manifest = "source = ['.']\n[dependencies]\ncurves = { path = 'curves' }\n\
                    rates = { path = 'chosen' }\n";
    write(&directory, "hgl.toml", manifest);
    let manifest = "source = ['.']\n[dependencies]\nrates = { path = '../other' }\n";
    write(&directory, "curves/hgl.toml", manifest);
    write(&directory, "chosen/hgl.toml", "source = ['.']\n");
    let chosen = write(&directory, "chosen/a.hgl", UGLY);
    let other = write(&directory, "other/b.hgl", UGLY);
    inside(&directory, &[], 0);
    assert_eq!(fs::read_to_string(&chosen).unwrap(), UGLY);
    assert_eq!(fs::read_to_string(&other).unwrap(), NEAT);
}

/// A library's manifest may name one inside the project, so a wrong one stops
/// the command, wherever it is. A library that is not there names none.
#[test]
fn with_no_path_a_librarys_manifest_has_to_be_readable() {
    let directory = scratch("unreadable_library");
    let project = directory.join("project");
    let manifest = "source = ['.']\n[dependencies]\ncurves = { path = '../curves' }\n";
    write(&project, "hgl.toml", manifest);
    let own = write(&project, "a.hgl", UGLY);
    inside(&project, &["--check"], 1);

    write(&directory, "curves/hgl.toml", "source = 1\n");
    let refused = || {
        let output = inside(&project, &[], 2);
        let errors = text(&output.stderr);
        assert!(errors.contains("curves"), "{errors}");
        assert_eq!(fs::read_to_string(&own).unwrap(), UGLY);
    };
    refused();
    #[cfg(unix)]
    {
        let file = directory.join("curves/hgl.toml");
        fs::remove_file(&file).unwrap();
        std::os::unix::fs::symlink("nowhere", &file).unwrap();
        refused();
    }

    // No library is looked for where a path is given.
    inside(&project, &["a.hgl"], 0);
    assert_eq!(fs::read_to_string(&own).unwrap(), NEAT);
}

#[test]
fn a_file_has_the_width_of_the_nearest_manifest() {
    let directory = scratch("nearest");
    write(&directory, "hgl.toml", "[format]\nwidth = 40\n");
    write(&directory, "inner/hgl.toml", "");
    let outer = write(&directory, "a.hgl", LONG);
    let inner = write(&directory, "inner/b.hgl", LONG);

    let output = hgl(&["format", &directory.display().to_string()]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert_eq!(fs::read_to_string(&outer).unwrap(), SHORT);
    assert_eq!(fs::read_to_string(&inner).unwrap(), LONG);

    // `--name` finds the manifest of the text on standard input.
    assert_eq!(text(&piped(&["--name", &outer], LONG).stdout), SHORT);
    assert_eq!(text(&piped(&["--name", &inner], LONG).stdout), LONG);
}

#[test]
fn a_text_in_a_new_directory_has_the_width_of_the_project_around_it() {
    let directory = scratch("unsaved");
    write(&directory, "hgl.toml", "[format]\nwidth = 40\n");
    let named = |name: &str| directory.join(name).display().to_string();
    for name in ["new/a.hgl", "new/below/a.hgl"] {
        let output = piped(&["--name", &named(name)], LONG);
        assert_eq!(text(&output.stdout), SHORT, "{name}");
    }

    // Any other fault of a directory is no missing one.
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink("nowhere", directory.join("link")).unwrap();
        let output = piped(&["--name", &named("link/a.hgl")], LONG);
        assert_eq!(output.status.code(), Some(2), "{output:?}");
    }
}

/// LIB-11: no way of naming a file of a fetched library changes it.
#[test]
fn a_fetched_library_is_never_changed() {
    let directory = scratch("fetched");
    let library = directory.join("cache/lib/commit");
    write(&library, "hgl.toml", "source = ['.']\n");
    let source = write(&library, "a.hgl", UGLY);
    let own = write(&directory, "own.hgl", UGLY);
    let run = |place: &Path, arguments: &[&str]| {
        Command::new(hgl_test_paths::path!("CARGO_BIN_EXE_hgl"))
            .current_dir(place)
            .env("HGL_LIBRARY_CACHE", directory.join("cache"))
            .arg("format")
            .args(arguments)
            .output()
            .expect("the hgl binary runs")
    };
    let refused = |place: &Path, arguments: &[&str]| {
        let output = run(place, arguments);
        assert_eq!(output.status.code(), Some(2), "{arguments:?}: {output:?}");
        assert!(text(&output.stderr).contains("LIB-11"), "{output:?}");
        assert_eq!(fs::read_to_string(&source).unwrap(), UGLY);
    };
    refused(&library, &[]);
    refused(&library, &["."]);
    refused(&library, &["--width", "80", "a.hgl"]);
    refused(&directory, &[&source]);
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&source, directory.join("link.hgl")).unwrap();
        refused(&directory, &["link.hgl"]);
    }

    // To look is no change, and the project's own files are formatted.
    assert_eq!(run(&library, &["--check"]).status.code(), Some(1));
    assert_eq!(run(&directory, &["own.hgl"]).status.code(), Some(0));
    assert_eq!(fs::read_to_string(&own).unwrap(), NEAT);
}

/// LIB-11: the cache may lie under the project's own `source`. With no path
/// none of its libraries is visited, by a link neither.
#[test]
fn with_no_path_a_cache_inside_the_project_is_not_visited() {
    let directory = scratch("cache_inside");
    write(&directory, "hgl.toml", "source = ['.']\n");
    let fetched = write(&directory, "cache/lib/commit/a.hgl", UGLY);
    let own = write(&directory, "own.hgl", UGLY);
    #[cfg(unix)]
    std::os::unix::fs::symlink("cache/lib/commit", directory.join("linked")).unwrap();
    let run = |arguments: &[&str]| {
        Command::new(hgl_test_paths::path!("CARGO_BIN_EXE_hgl"))
            .current_dir(&directory)
            .env("HGL_LIBRARY_CACHE", directory.join("cache"))
            .arg("format")
            .args(arguments)
            .output()
            .expect("the hgl binary runs")
    };
    let output = run(&["--check"]);
    let listed = text(&output.stdout);
    assert!(
        listed.ends_with("1 file would change, 0 have the layout\n"),
        "{listed}"
    );
    let output = run(&[]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert_eq!(fs::read_to_string(&own).unwrap(), NEAT);
    assert_eq!(fs::read_to_string(&fetched).unwrap(), UGLY);
}

/// Runs `hgl format` with no path in the project at `directory`, which has its
/// cache in `cache`. A file of the project's own is formatted, and the files
/// `others` stay as they are.
fn only_its_own_is_formatted(directory: &Path, others: &[&str]) {
    let own = write(directory, "own.hgl", UGLY);
    let output = Command::new(hgl_test_paths::path!("CARGO_BIN_EXE_hgl"))
        .current_dir(directory)
        .env("HGL_LIBRARY_CACHE", directory.join("cache"))
        .arg("format")
        .output()
        .expect("the hgl binary runs");
    assert_eq!(output.status.code(), Some(0), "{own}: {output:?}");
    assert_eq!(fs::read_to_string(&own).unwrap(), NEAT, "{own}");
    for other in others {
        assert_eq!(fs::read_to_string(other).unwrap(), UGLY, "{other}");
    }
}

const COMMIT: &str = "0123456789abcdef0123456789abcdef01234567";

/// LIB-11: a `path` may lead into the cache, from the project or from a library
/// of it. A fetched tree's root manifest is not read, so a wrong one stops
/// nothing, whether it was fetched so or damaged since.
#[test]
fn with_no_path_a_path_library_in_the_cache_is_not_read() {
    let tree = format!("cache/lib/{COMMIT}");
    let through = format!("../{tree}");
    for (name, dependency, near) in [
        ("cache_direct", tree.as_str(), "."),
        ("cache_through", "near", through.as_str()),
    ] {
        let directory = scratch(name);
        let manifest =
            format!("source = ['.']\n[dependencies]\nlib = {{ path = '{dependency}' }}\n");
        write(&directory, "hgl.toml", &manifest);
        let manifest = format!("source = ['.']\n[dependencies]\nfar = {{ path = '{near}' }}\n");
        write(&directory, "near/hgl.toml", &manifest);
        write(&directory, &format!("{tree}/hgl.toml"), "source = 1\n");
        let fetched = write(&directory, &format!("{tree}/a.hgl"), UGLY);
        let cache = hgl_fetch::Cache::new(directory.join("cache"));
        cache.index_fixture("lib", COMMIT);
        only_its_own_is_formatted(&directory, &[&fetched]);

        write(&directory, &format!("{tree}/hgl.toml"), "source = 2\n");
        assert!(!cache.has("lib", COMMIT), "{name}: it is damaged");
        only_its_own_is_formatted(&directory, &[&fetched]);
    }
}

/// LIB-7, LIB-11: an install lock left in `.inventory/NAME/install.lock` is
/// not an inventory, so an ordinary path library at `cache/NAME/install.lock`
/// still has its manifest read and its own path dependencies excluded.
#[test]
fn with_no_path_an_install_lock_does_not_hide_a_path_library_below_the_cache() {
    let directory = scratch("cache_install_lock");
    let manifest = "source = ['.']\n[dependencies]\nlib = { path = 'cache/lib/install.lock' }\n";
    write(&directory, "hgl.toml", manifest);
    write(&directory, "cache/.inventory/lib/install.lock", "");
    write(
        &directory,
        "cache/lib/install.lock/hgl.toml",
        "source = ['.']\n[dependencies]\nsibling = { path = '../../../sibling' }\n",
    );
    write(&directory, "sibling/hgl.toml", "source = ['.']\n");
    let local = write(&directory, "cache/lib/install.lock/a.hgl", UGLY);
    let sibling = write(&directory, "sibling/b.hgl", UGLY);
    only_its_own_is_formatted(&directory, &[&local, &sibling]);
}

/// LIB-7, LIB-11: only the root `NAME/COMMIT` of a fetched checkout is
/// restricted to no local dependencies. A nested directory inside a valid
/// checkout used by `path` can name local dependencies, which stay untouched.
#[test]
fn with_no_path_a_nested_path_library_in_a_fetched_checkout_is_read() {
    let directory = scratch("cache_nested_path");
    let checkout = format!("cache/bundle/{COMMIT}");
    let inner = format!("{checkout}/inner");
    write(
        &directory,
        "hgl.toml",
        &format!("source = ['.']\n[dependencies]\ninner = {{ path = '{inner}' }}\n"),
    );
    write(
        &directory,
        &format!("{checkout}/hgl.toml"),
        "source = ['hgl']\n[library]\nname = 'bundle'\n",
    );
    write(
        &directory,
        &format!("{inner}/hgl.toml"),
        "source = ['.']\n[library]\nname = 'inner'\n\
         [dependencies]\nsibling = { path = '../../../../sibling' }\n",
    );
    let nested = write(&directory, &format!("{inner}/a.hgl"), UGLY);
    let cache = hgl_fetch::Cache::new(directory.join("cache"));
    cache.index_fixture("bundle", COMMIT);
    assert!(cache.has("bundle", COMMIT));

    write(&directory, "sibling/hgl.toml", "source = ['.']\n");
    let sibling = write(&directory, "sibling/b.hgl", UGLY);
    only_its_own_is_formatted(&directory, &[&nested, &sibling]);
}

/// LIB-7: a library that was not fetched may name another by its directory,
/// also where it lies below the cache. That other one is not visited.
#[test]
fn with_no_path_an_ordinary_library_below_the_cache_is_read() {
    for (name, local, sibling) in [
        ("cache_local", "cache/local", "../../sibling"),
        ("cache_local_deep", "cache/local/deep", "../../../sibling"),
    ] {
        let directory = scratch(name);
        let manifest = format!("source = ['.']\n[dependencies]\nlocal = {{ path = '{local}' }}\n");
        write(&directory, "hgl.toml", &manifest);
        let manifest =
            format!("source = ['.']\n[dependencies]\nsibling = {{ path = '{sibling}' }}\n");
        write(&directory, &format!("{local}/hgl.toml"), &manifest);
        write(&directory, "sibling/hgl.toml", "source = ['.']\n");
        let local = write(&directory, &format!("{local}/a.hgl"), UGLY);
        let sibling = write(&directory, "sibling/b.hgl", UGLY);
        only_its_own_is_formatted(&directory, &[&local, &sibling]);
    }
}

/// LIB-12: as for the project's own, only a file is a manifest. A pipe is not
/// opened: here it would give a manifest that is refused.
#[cfg(unix)]
#[test]
fn with_no_path_a_librarys_manifest_that_is_a_pipe_is_not_read() {
    let directory = scratch("manifest_pipe");
    let manifest = "source = ['.']\n[dependencies]\ncurves = { path = 'curves' }\n";
    write(&directory, "hgl.toml", manifest);
    write(&directory, "a.hgl", UGLY);
    fs::create_dir(directory.join("curves")).unwrap();
    let pipe = directory.join("curves/hgl.toml");
    let made = Command::new("mkfifo").arg(&pipe).status().unwrap();
    assert!(made.success());
    // It waits for a reader, so a command that opens the pipe ends too.
    let mut writer = Command::new("sh")
        .args(["-c", "echo 'source = 1' > \"$0\""])
        .arg(&pipe)
        .spawn()
        .unwrap();
    let output = Command::new(hgl_test_paths::path!("CARGO_BIN_EXE_hgl"))
        .current_dir(&directory)
        .args(["format", "--check"])
        .output()
        .expect("the hgl binary runs");
    writer.kill().unwrap();
    writer.wait().unwrap();
    assert_eq!(output.status.code(), Some(1), "{output:?}");
}

/// The row of the cheat sheet on `hgl format` with no path, in a copy of its
/// sources: its own files are formatted, and the libraries beside them are not.
#[test]
fn the_cheat_sheets_libraries_are_not_visited() {
    let directory = copied(&workspace().join("docs/cheat-sheet"), "sheet_libraries");
    let own = write(&directory, "new.hgl", UGLY);
    let libraries = ["curves/hgl/points.hgl", "units/hgl/rate.hgl"]
        .map(|library| write(&directory, library, UGLY));
    let output = Command::new(hgl_test_paths::path!("CARGO_BIN_EXE_hgl"))
        .current_dir(&directory)
        .arg("format")
        .output()
        .expect("the hgl binary runs");
    // Some of the sheet's sources show a syntax error.
    assert_ne!(output.status.code(), Some(2), "{output:?}");
    assert_eq!(fs::read_to_string(&own).unwrap(), NEAT);
    for library in &libraries {
        assert_eq!(fs::read_to_string(library).unwrap(), UGLY, "{library}");
    }
}

/// LIB-9: with no path the manifest is the project's, as for `hgl check`.
#[test]
fn a_project_whose_tables_disagree_is_refused() {
    let directory = scratch("tables");
    let manifest = "source = ['.']\n[dependencies]\na = { path = 'x' }\n\
                    [test-dependencies]\na = { path = 'y' }\n";
    write(&directory, "hgl.toml", manifest);
    write(&directory, "a.hgl", UGLY);
    let output = inside(&directory, &["--check"], 2);
    assert!(text(&output.stderr).contains("dependencies.a"));
}

/// The manifest that the cheat sheet shows: its width of 100 breaks a line
/// that the usual 120 leaves whole.
#[test]
fn the_cheat_sheets_width_is_used() {
    let line = format!("const A: list<i64> = [{}]\n", ["1000000"; 9].join(", "));
    assert!((101..=120).contains(&line.trim_end().len()), "{line}");
    let before = format!("module m\n{line}");
    let name = workspace().join("docs/cheat-sheet/new.hgl");
    let name = name.display().to_string();
    assert_eq!(text(&piped(&[], &before).stdout), before);
    let after = text(&piped(&["--name", &name], &before).stdout);
    assert!(after.lines().all(|line| line.len() <= 100), "{after}");
}

#[test]
fn a_wrong_width_is_an_error_at_its_key() {
    let directory = scratch("wrong_width");
    let manifest = "source = ['.']\n[format]\nwidth = 39\n";
    write(&directory, "hgl.toml", manifest);
    let first = write(&directory, "a.hgl", UGLY);
    write(&directory, "b.hgl", UGLY);
    let reason = "`format.width`: must be a whole number from 40 to 400";

    for arguments in [&[][..], &["."], &["--stdin"]] {
        let output = inside(&directory, arguments, 2);
        let errors = text(&output.stderr);
        assert_eq!(errors.matches(reason).count(), 1, "said once: {errors}");
    }
    assert_eq!(fs::read_to_string(&first).unwrap(), UGLY);
    // With a width given, no manifest is asked for one.
    inside(&directory, &["--width", "80", "."], 0);
    assert_eq!(fs::read_to_string(&first).unwrap(), NEAT);
}

/// The repository's own HGL that is kept in the layout. The fixtures are not:
/// Rust tests name their lines (`docs/design/formatter.md`). A failure shows
/// what `hgl format examples` would change.
#[test]
fn the_examples_have_the_layout() {
    let examples = workspace().join("examples").display().to_string();
    let output = hgl(&["format", "--check", &examples]);
    if output.status.success() {
        return;
    }
    let directory = scratch("examples");
    let listed = text(&output.stdout);
    let mut changes = String::new();
    for path in listed
        .lines()
        .filter_map(|line| line.strip_prefix("would change: "))
    {
        let before = fs::read_to_string(path).unwrap();
        let after = text(&piped(&["--name", path], &before).stdout);
        let after = write(&directory, "after.hgl", &after);
        // Windows has no `diff`; there the names have to do.
        match Command::new("diff").args(["-u", path, &after]).output() {
            Ok(diff) => changes += &String::from_utf8_lossy(&diff.stdout),
            Err(error) => changes += &format!("no diff of {path}: {error}\n"),
        }
    }
    panic!(
        "run `hgl format examples`\n{listed}{}\n{changes}",
        text(&output.stderr)
    );
}

/// Copies an example to a scratch directory named `name`.
fn copied(example: &Path, name: &str) -> PathBuf {
    let to = scratch(name);
    copy_directory(example, &to);
    to
}

/// What `hgl test .` prints in `directory` with no target: the outcome of each
/// rejection case, and each case that a target would run. The line of a case
/// may move, so the digits after a file's name are left out. The error is what
/// it prints where it gives no such report: it rejects the sources, or fails
/// before it has checked them.
fn cases(directory: &Path) -> Result<(Option<i32>, String), String> {
    let output = Command::new(hgl_test_paths::path!("CARGO_BIN_EXE_hgl"))
        .current_dir(directory)
        .args(["test", "."])
        .env(PROGRESS, "off")
        .output()
        .expect("the hgl binary runs");
    let report = text(&output.stdout);
    let last = report.lines().last().unwrap_or_default();
    // With no target, status 2 is right only for cases that need one (TST-15).
    let reported = match output.status.code() {
        Some(0) => {
            last == "executable cases: none selected"
                || last == "no case was selected: this run shows nothing"
        }
        Some(2) => {
            last.starts_with("executable cases: ")
                && last.ends_with(" not run: no target was given to run a test on")
        }
        _ => false,
    };
    if !reported {
        return Err(format!(
            "{}\n{report}{}",
            output.status,
            text(&output.stderr)
        ));
    }
    let mut shown = String::new();
    for (number, part) in report.split(".hgl:").enumerate() {
        let part = if number == 0 {
            part
        } else {
            shown += ".hgl";
            part.trim_start_matches(|digit: char| digit.is_ascii_digit())
        };
        shown += part;
    }
    Ok((output.status.code(), shown))
}

/// The layout changes no result: the analyser accepts each example, and finds
/// the same cases in it, before and after its lines are laid out anew.
#[test]
fn an_example_checks_the_same_in_another_layout() {
    let mut examples: Vec<PathBuf> = fs::read_dir(workspace().join("examples"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.is_dir())
        .collect();
    examples.sort();
    assert!(!examples.is_empty());
    let changed = |example: &PathBuf| {
        let name = example.file_name().unwrap().to_string_lossy();
        let copy = copied(example, &format!("layouts/{name}"));
        let before = match cases(&copy) {
            Ok(before) => before,
            Err(problem) => return Some(format!("{name} gives no report as it is: {problem}")),
        };
        inside(&copy, &["--width", "60", "."], 0);
        match cases(&copy) {
            Ok(after) if after == before => None,
            after => Some(format!("{name}: {before:?} became {after:?}")),
        }
    };
    // Each thread takes every fourth one.
    let problems: Vec<String> = std::thread::scope(|scope| {
        let threads: Vec<_> = (0..4)
            .map(|first| {
                let examples = examples.iter().skip(first).step_by(4);
                scope.spawn(move || examples.filter_map(changed).collect::<Vec<_>>())
            })
            .collect();
        threads
            .into_iter()
            .flat_map(|thread| thread.join().unwrap())
            .collect()
    });
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

/// The `hgl format` commands of the trading desk's README print what it shows.
/// They need no SDK, so they are run here too. The README is read with the
/// line ends that a checkout on Windows may give it.
#[test]
fn the_trading_desk_is_formatted_as_shown() {
    let example = workspace().join("examples/trading-desk");
    let copy = copied(&example, "trading_desk");
    let readme = read_text(&example.join("README.md")).replace('\n', "\r\n");
    write(&copy, "README.md", &readme);
    let readme = read_text(&copy.join("README.md"));
    let mut commands = 0;
    for fence in readme.split("```console\n$ hgl format ").skip(1) {
        let (shown, _) = fence.split_once("```").expect("the fence ends");
        let (arguments, printed) = shown.split_once('\n').expect("a command line");
        let arguments: Vec<&str> = arguments.split(' ').collect();
        let output = inside(&copy, &arguments, 0);
        assert_eq!(text(&output.stdout), printed, "{arguments:?}");
        commands += 1;
    }
    assert_eq!(commands, 2);
}
