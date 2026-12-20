//! The lock (LIB-10; items 6 and 8).

use std::collections::BTreeMap;
use std::path::Path;

use super::{commit, manifest};
use crate::{Library, Lock, Manifest, OutOfStep, Release, Source, check_in_step};

fn release(text: &str) -> Release {
    Release::parse(text).expect("a release")
}

fn read(text: &str) -> Lock {
    let (lock, warnings) = Lock::parse(Path::new("/p/hgl.lock"), text).expect("reads");
    assert_eq!(warnings, []);
    lock
}

/// A lock holding every kind of entry.
fn full_lock() -> Lock {
    let project = manifest(&format!(
        r#"
[dependencies]
std = "2026.12.1"
pricing = {{ git = "https://e.org/pricing", release = "2026.11.2" }}
local = {{ path = "../local" }}

[test-dependencies]
fixed = {{ git = "https://e.org/fixed", rev = "{}" }}
"#,
        commit('f')
    ));
    let local_deps = manifest("[dependencies]\nx = { path = \"../x\" }\n").dependencies;
    Lock::new(
        &project,
        vec![
            Library {
                name: "std".into(),
                source: Source::Release {
                    release: release("2026.12.1"),
                    git: "https://github.com/hhenson/hgl_std".into(),
                    commit: commit('1'),
                },
                test: false,
            },
            Library {
                name: "fixed".into(),
                source: Source::Rev {
                    rev: commit('f'),
                    git: "https://e.org/fixed".into(),
                    commit: commit('f'),
                },
                test: true,
            },
            Library {
                name: "local".into(),
                source: Source::Path {
                    path: "../local".into(),
                    dependencies: local_deps,
                },
                test: false,
            },
            Library {
                name: "pricing".into(),
                source: Source::Release {
                    release: release("2026.11.2"),
                    git: "https://e.org/pricing".into(),
                    commit: commit('2'),
                },
                test: false,
            },
        ],
    )
}

#[test]
fn a_lock_is_written_and_read_back_unchanged() {
    // LIB-10
    let lock = full_lock();
    let text = lock.write();
    let back = read(&text);
    // Writing puts the libraries in name order.
    let mut sorted = lock.clone();
    sorted.libraries.sort_by(|a, b| a.name.cmp(&b.name));
    assert_eq!(back, sorted);
    assert_eq!(back.write(), text);
}

#[test]
fn a_lock_is_the_same_bytes_for_the_same_content() {
    // LIB-10
    let lock = full_lock();
    let mut reversed = lock.clone();
    reversed.libraries.reverse();
    assert_eq!(lock.write(), reversed.write());
    assert_eq!(lock.write(), lock.write());
}

#[test]
fn a_lock_has_project_first_then_libraries_in_name_order() {
    // LIB-10
    let text = full_lock().write();
    let expected = format!(
        r#"[project.dependencies]
local = {{ path = "../local" }}
pricing = {{ git = "https://e.org/pricing", release = "2026.11.2" }}
std = "2026.12.1"

[project.test-dependencies]
fixed = {{ git = "https://e.org/fixed", rev = "{f}" }}

[[library]]
name = "fixed"
rev = "{f}"
git = "https://e.org/fixed"
commit = "{f}"
test = true

[[library]]
name = "local"
path = "../local"

[library.dependencies]
x = {{ path = "../x" }}

[[library]]
name = "pricing"
release = "2026.11.2"
git = "https://e.org/pricing"
commit = "{two}"

[[library]]
name = "std"
release = "2026.12.1"
git = "https://github.com/hhenson/hgl_std"
commit = "{one}"
"#,
        f = commit('f'),
        two = commit('2'),
        one = commit('1')
    );
    assert_eq!(text, expected);
}

#[test]
fn a_table_with_no_entry_is_left_out() {
    // LIB-10
    let project = manifest("[dependencies]\nstd = \"2026.12.1\"\n");
    let text = Lock::new(&project, vec![]).write();
    assert_eq!(text, "[project.dependencies]\nstd = \"2026.12.1\"\n");
    assert_eq!(Lock::new(&manifest(""), vec![]).write(), "");
}

#[test]
fn a_bad_lock_is_refused_naming_the_key() {
    // LIB-10
    let err = |text: &str| {
        Lock::parse(Path::new("/p/hgl.lock"), text)
            .expect_err("refused")
            .to_string()
    };
    assert!(err("[[library]]\nname = \"a\"\n").contains("`library[0]`"));
    assert!(
        err("[[library]]\nname = \"a\"\nrelease = \"x\"\ngit = \"g\"\ncommit = \"c\"\n")
            .contains("`library[0].release`")
    );
    assert!(
        err("[[library]]\nname = \"a\"\npath = \"p\"\ngit = \"g\"\n").contains("`path` with `git`")
    );
    let twice =
        "[[library]]\nname = \"a\"\npath = \"p\"\n[[library]]\nname = \"a\"\npath = \"q\"\n";
    assert!(err(twice).contains("locked twice"));
    assert!(
        err("[project.dependencies]\na = \"2026.12.1\"\n").contains("`project.dependencies.a`")
    );
    assert!(err("not toml [").contains("/p/hgl.lock"));
}

#[test]
fn an_unknown_key_of_a_lock_is_a_warning() {
    // LIB-6
    let (_, warnings) = Lock::parse(
        Path::new("/p/hgl.lock"),
        "future = 1\n[[library]]\nname = \"a\"\npath = \"p\"\nnote = 2\n",
    )
    .expect("reads");
    let keys: Vec<&str> = warnings.iter().map(|w| w.key.as_str()).collect();
    assert_eq!(keys, ["future", "library[0].note"]);
}

fn project_text() -> &'static str {
    "[dependencies]\nstd = \"2026.12.1\"\npricing = { git = \"https://e.org/p\", release = \"2026.11.2\" }\n[test-dependencies]\nt = { path = \"../t\" }\n"
}

fn project_lock() -> (Manifest, Lock) {
    let project = manifest(project_text());
    let lock = Lock::new(&project, vec![]);
    (project, lock)
}

#[test]
fn a_lock_is_in_step_with_its_own_manifest() {
    // LIB-10
    let (project, lock) = project_lock();
    assert_eq!(
        check_in_step(Some(&lock), &project, &BTreeMap::new()),
        Ok(())
    );
    // The same project read back from the written lock.
    let again = read(&lock.write());
    assert_eq!(
        check_in_step(Some(&again), &project, &BTreeMap::new()),
        Ok(())
    );
}

#[test]
fn a_changed_added_or_removed_entry_is_out_of_step() {
    // LIB-10
    let (_, lock) = project_lock();
    let step = |text: &str| check_in_step(Some(&lock), &manifest(text), &BTreeMap::new());
    let changed = project_text().replace("2026.12.1", "2026.12.2");
    assert_eq!(
        step(&changed),
        Err(OutOfStep::Entry {
            table: "dependencies",
            name: "std".into()
        })
    );
    let added = format!(
        "{}other = {{ path = \"../o\" }}\n",
        project_text().replace("[test-dependencies]\nt = { path = \"../t\" }\n", "")
    );
    assert_eq!(
        step(&added),
        Err(OutOfStep::Entry {
            table: "dependencies",
            name: "other".into()
        })
    );
    let removed = project_text().replace("std = \"2026.12.1\"\n", "");
    assert_eq!(
        step(&removed),
        Err(OutOfStep::Entry {
            table: "dependencies",
            name: "std".into()
        })
    );
    let test_added = format!("{}u = {{ path = \"../u\" }}\n", project_text());
    assert_eq!(
        step(&test_added),
        Err(OutOfStep::Entry {
            table: "test-dependencies",
            name: "u".into()
        })
    );
    // A message names the entry.
    assert!(
        step(&changed)
            .unwrap_err()
            .to_string()
            .contains("`dependencies.std`")
    );
}

#[test]
fn an_entry_moved_between_the_two_tables_is_out_of_step() {
    // LIB-10
    let (_, lock) = project_lock();
    let moved = "[dependencies]\nstd = \"2026.12.1\"\npricing = { git = \"https://e.org/p\", release = \"2026.11.2\" }\nt = { path = \"../t\" }\n";
    assert_eq!(
        check_in_step(Some(&lock), &manifest(moved), &BTreeMap::new()),
        Err(OutOfStep::Entry {
            table: "dependencies",
            name: "t".into()
        })
    );
}

#[test]
fn entries_in_another_order_or_spacing_are_in_step() {
    // LIB-10
    let (_, lock) = project_lock();
    let shuffled = "[test-dependencies]\nt={path=\"../t\"}\n\n\n[dependencies]\npricing = {release=\"2026.11.2\",   git = \"https://e.org/p\"}\nstd   =   \"2026.12.1\"\n";
    assert_eq!(
        check_in_step(Some(&lock), &manifest(shuffled), &BTreeMap::new()),
        Ok(())
    );
    // And a lock read from a file that is written in another order.
    let file = "[project.test-dependencies]\nt = { path = \"../t\" }\n[project.dependencies]\nstd = \"2026.12.1\"\npricing = { release = \"2026.11.2\", git = \"https://e.org/p\" }\n";
    assert_eq!(
        check_in_step(
            Some(&read(file)),
            &manifest(project_text()),
            &BTreeMap::new()
        ),
        Ok(())
    );
}

#[test]
fn a_project_with_one_path_entry_is_in_step_after_one_fetch() {
    // LIB-10
    let project = manifest("[dependencies]\nlocal = { path = \"../local\" }\n");
    let library = Library {
        name: "local".into(),
        source: Source::Path {
            path: "../local".into(),
            dependencies: Default::default(),
        },
        test: false,
    };
    let lock = Lock::new(&project, vec![library]);
    let local = manifest("[library]\nname = \"local\"\n");
    let paths = BTreeMap::from([("local".to_owned(), local)]);
    assert_eq!(check_in_step(Some(&lock), &project, &paths), Ok(()));
    // The path library's own dependencies changed.
    let mut changed =
        manifest("[library]\nname = \"local\"\n[dependencies]\nx = { path = \"../x\" }\n");
    let paths = BTreeMap::from([("local".to_owned(), changed.clone())]);
    assert_eq!(
        check_in_step(Some(&lock), &project, &paths),
        Err(OutOfStep::PathDependencies {
            name: "local".into()
        })
    );
    // The manifest of a path library that is not given.
    assert_eq!(
        check_in_step(Some(&lock), &project, &BTreeMap::new()),
        Err(OutOfStep::PathManifestMissing {
            name: "local".into()
        })
    );
    // Back as the lock has it.
    changed.dependencies.clear();
    let paths = BTreeMap::from([("local".to_owned(), changed)]);
    assert_eq!(check_in_step(Some(&lock), &project, &paths), Ok(()));
}

#[test]
fn a_release_or_rev_library_has_no_manifest_compared() {
    // LIB-10: a release is fixed by its tag and a rev by its commit.
    let (project, lock) = project_lock();
    let mut lock = lock;
    lock.libraries.push(Library {
        name: "pricing".into(),
        source: Source::Release {
            release: release("2026.11.2"),
            git: "https://e.org/p".into(),
            commit: commit('2'),
        },
        test: false,
    });
    assert_eq!(
        check_in_step(Some(&lock), &project, &BTreeMap::new()),
        Ok(())
    );
}

#[test]
fn a_missing_lock_is_in_step_with_a_manifest_that_names_no_library() {
    // LIB-10
    assert_eq!(
        check_in_step(None, &manifest("source = [\"src\"]\n"), &BTreeMap::new()),
        Ok(())
    );
    assert_eq!(
        check_in_step(None, &manifest(project_text()), &BTreeMap::new()),
        Err(OutOfStep::NoLock)
    );
}
