//! The lock (LIB-10; items 6 and 8).

use std::collections::BTreeMap;
use std::path::Path;

use super::{commit, manifest};
use crate::{
    Library, Lock, LockGraph, Manifest, OutOfStep, Release, Requirement, Source, Tree,
    check_in_step, resolve,
};

fn release(text: &str) -> Release {
    Release::parse(text).expect("a release")
}

fn read(text: &str) -> Lock {
    let (lock, warnings) = Lock::parse(Path::new("/p/hgl.lock"), text).expect("reads");
    assert_eq!(warnings, []);
    lock
}

/// LIB-7, LIB-14: the entry a library's source is named by, which the
/// manifest reads as the same source.
#[test]
fn a_library_gives_the_entry_that_names_its_source() {
    let git = |git: &str| Source::Release {
        release: release("2026.12.1"),
        git: git.to_owned(),
        commit: commit('a'),
    };
    let rev = Source::Rev {
        rev: commit('b'),
        git: "https://e.org/x".to_owned(),
        commit: commit('b'),
    };
    let path = Source::Path {
        path: "local/../x".into(),
        dependencies: Default::default(),
    };
    for (name, source, wanted) in [
        (
            "std",
            git(crate::STD_ADDRESS),
            "std = \"2026.12.1\"".to_owned(),
        ),
        (
            "x",
            git("https://e.org/x"),
            "x = { git = \"https://e.org/x\", release = \"2026.12.1\" }".to_owned(),
        ),
        (
            "std",
            rev,
            format!(
                "std = {{ git = \"https://e.org/x\", rev = \"{}\" }}",
                commit('b')
            ),
        ),
        ("std", path, "std = { path = \"local/../x\" }".to_owned()),
    ] {
        let library = Library {
            name: name.to_owned(),
            source,
            test: false,
        };
        assert_eq!(library.entry(), wanted);
        manifest(&format!("[dependencies]\n{wanted}\n"));
    }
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

#[test]
fn lock_warnings_distinguish_literal_keys_from_nested_fields() {
    // LIB-6: the root key spells the entire path of the unknown entry field.
    let (lock, warnings) = Lock::parse(
        Path::new("/p/hgl.lock"),
        r#"
'project.dependencies.a."x.y"' = 1
[project]
"x.y" = 2
[project.dependencies]
a = { path = "a", "x.y" = 3 }
[[library]]
name = "a"
path = "a"
"x.y" = 4
"#,
    )
    .expect("reads");
    let keys: Vec<_> = warnings.iter().map(|w| w.key.as_str()).collect();
    assert_eq!(
        keys,
        [
            r#"library[0]."x.y""#,
            r#"project.dependencies.a."x.y""#,
            r#"project."x.y""#,
            r#""project.dependencies.a.\"x.y\"""#,
        ]
    );
    // Ignoring the four keys leaves the same project entry and locked path.
    let project = manifest("[dependencies]\na = { path = 'a' }\n");
    assert_eq!(lock, lock_of(&project));
}

fn project_text() -> &'static str {
    "[dependencies]\nstd = \"2026.12.1\"\npricing = { git = \"https://e.org/p\", release = \"2026.11.2\" }\n[test-dependencies]\nt = { path = \"../t\" }\n"
}

/// The lock that resolving `project` gives, with a tree at commit `1`s for
/// each library and no dependencies for a `path` library.
fn lock_of(project: &Manifest) -> Lock {
    let libraries = resolve(project, |name, _| {
        let text = format!("[library]\nname = \"{name}\"\n");
        let parsed = Manifest::parse(Path::new("/t/hgl.toml"), &text).expect("reads");
        let is_path = matches!(
            project.requirements()[name].requirement,
            Requirement::Path { .. }
        );
        Ok(Tree {
            manifest: parsed.manifest,
            commit: (!is_path).then(|| commit('1')),
        })
    })
    .expect("resolves");
    Lock::new(project, libraries)
}

/// A step check with the manifest of each library, none of which uses another.
fn step(lock: &Lock, project: &Manifest) -> Result<(), OutOfStep> {
    let manifests = lock
        .libraries
        .iter()
        .map(|l| {
            (
                l.name.clone(),
                manifest(&format!("[library]\nname = \"{}\"\n", l.name)),
            )
        })
        .collect();
    check_in_step(Some(lock), project, &manifests)
}

fn project_lock() -> (Manifest, Lock) {
    let project = manifest(project_text());
    let lock = lock_of(&project);
    (project, lock)
}

#[test]
fn a_lock_is_in_step_with_its_own_manifest() {
    // LIB-10
    let (project, lock) = project_lock();
    assert_eq!(step(&lock, &project), Ok(()));
    // The same project read back from the written lock.
    let again = read(&lock.write());
    assert_eq!(step(&again, &project), Ok(()));
}

#[test]
fn a_changed_added_or_removed_entry_is_out_of_step() {
    // LIB-10
    let (_, lock) = project_lock();
    let now = |text: &str| step(&lock, &manifest(text));
    let changed = project_text().replace("2026.12.1", "2026.12.2");
    assert_eq!(
        now(&changed),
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
        now(&added),
        Err(OutOfStep::Entry {
            table: "dependencies",
            name: "other".into()
        })
    );
    let removed = project_text().replace("std = \"2026.12.1\"\n", "");
    assert_eq!(
        now(&removed),
        Err(OutOfStep::Entry {
            table: "dependencies",
            name: "std".into()
        })
    );
    let test_added = format!("{}u = {{ path = \"../u\" }}\n", project_text());
    assert_eq!(
        now(&test_added),
        Err(OutOfStep::Entry {
            table: "test-dependencies",
            name: "u".into()
        })
    );
    // A message names the entry.
    assert!(
        now(&changed)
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
        step(&lock, &manifest(moved)),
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
    assert_eq!(step(&lock, &manifest(shuffled)), Ok(()));
    // And a lock whose tables are written in another order.
    let text = lock.write().replace(
        "pricing = { git = \"https://e.org/p\", release = \"2026.11.2\" }\nstd = \"2026.12.1\"",
        "std = \"2026.12.1\"\npricing = { release = \"2026.11.2\", git = \"https://e.org/p\" }",
    );
    assert_ne!(text, lock.write());
    assert_eq!(step(&read(&text), &manifest(project_text())), Ok(()));
}

#[test]
fn a_project_with_one_path_entry_is_in_step_after_one_fetch() {
    // LIB-10
    let project = manifest("[dependencies]\nlocal = { path = \"../local\" }\n");
    let lock = lock_of(&project);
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
fn a_truncated_lock_is_out_of_step() {
    // LIB-10: every library the project names has a row.
    let (project, lock) = project_lock();
    for dropped in ["pricing", "std", "t"] {
        let mut truncated = lock.clone();
        truncated.libraries.retain(|l| l.name != dropped);
        assert_eq!(
            step(&truncated, &project),
            Err(OutOfStep::NoLibrary {
                name: dropped.into()
            })
        );
    }
    // Rows with no `[project]` tables: the entries differ first.
    let bare = read("[[library]]\nname = \"local\"\npath = \"../local\"\n");
    let project = manifest("[dependencies]\nlocal = { path = \"../local\" }\n");
    assert!(step(&bare, &project).is_err());
    // A project table with the entry and no row at all.
    let only_tables = read("[project.dependencies]\nlocal = { path = \"../local\" }\n");
    assert_eq!(only_tables.libraries, []);
    assert_eq!(
        check_in_step(Some(&only_tables), &project, &BTreeMap::new()),
        Err(OutOfStep::NoLibrary {
            name: "local".into()
        })
    );
}

#[test]
fn a_shared_requirement_is_checked_once_before_orphans() {
    // LIB-3, LIB-9, LIB-10: the higher test release still serves both tables.
    let project =
        manifest("[dependencies]\nstd = \"2026.12.1\"\n[test-dependencies]\nstd = \"2026.12.2\"\n");
    let mut lock = lock_of(&project);
    assert_eq!(step(&lock, &project), Ok(()));
    assert!(!lock.libraries[0].test);
    let Source::Release { release: held, .. } = &mut lock.libraries[0].source else {
        panic!("expected a release");
    };
    *held = release("2026.12.1");
    assert_eq!(
        step(&lock, &project),
        Err(OutOfStep::Library { name: "std".into() })
    );
    // Renaming the row makes it an orphan and leaves std missing.
    lock.libraries[0].name = "extra".into();
    assert_eq!(
        step(&lock, &project),
        Err(OutOfStep::NoLibrary { name: "std".into() })
    );
}

#[test]
fn an_in_memory_lock_must_have_only_one_row_per_library() {
    // LIB-10: even identical rows count twice, in either order.
    let project = manifest("[dependencies]\nstd = \"2026.12.1\"\n");
    let mut lock = lock_of(&project);
    assert_eq!(step(&lock, &project), Ok(()));
    let duplicate = Err(OutOfStep::Library { name: "std".into() });
    lock.libraries.push(lock.libraries[0].clone());
    assert_eq!(step(&lock, &project), duplicate);
    lock.libraries[1].test = true;
    assert_eq!(step(&lock, &project), duplicate);
    lock.libraries.reverse();
    assert_eq!(step(&lock, &project), duplicate);
}

#[test]
fn a_row_that_is_not_what_its_entry_resolves_to_is_out_of_step() {
    // LIB-10
    let (project, lock) = project_lock();
    let wrong = |edit: &dyn Fn(&mut Library)| {
        let mut changed = lock.clone();
        let row = changed
            .libraries
            .iter_mut()
            .find(|l| l.name == "pricing")
            .expect("row");
        edit(row);
        step(&changed, &project)
    };
    let expect = Err(OutOfStep::Library {
        name: "pricing".into(),
    });
    // An earlier release than the entry names.
    assert_eq!(
        wrong(&|l| {
            if let Source::Release { release, .. } = &mut l.source {
                *release = Release::parse("2026.11.1").unwrap();
            }
        }),
        expect
    );
    // Another address.
    assert_eq!(
        wrong(&|l| {
            if let Source::Release { git, .. } = &mut l.source {
                *git = "https://e.org/other".into();
            }
        }),
        expect
    );
    // A `path` where the entry is a release, and a wrong `test` mark.
    assert_eq!(
        wrong(&|l| l.source = Source::Path {
            path: "../p".into(),
            dependencies: Default::default()
        }),
        expect
    );
    assert_eq!(wrong(&|l| l.test = true), expect);
    // A later release than the entry names is taken: the greatest named wins (LIB-3).
    assert_eq!(
        wrong(&|l| {
            if let Source::Release { release, .. } = &mut l.source {
                *release = Release::parse("2026.12.5").unwrap();
            }
        }),
        Ok(())
    );
}

#[test]
fn a_changed_resolved_path_is_out_of_step() {
    // LIB-10
    let project = manifest("[dependencies]\nlocal = { path = \"../local\" }\n");
    let mut lock = lock_of(&project);
    lock.libraries[0].source = Source::Path {
        path: "../elsewhere".into(),
        dependencies: Default::default(),
    };
    assert_eq!(
        step(&lock, &project),
        Err(OutOfStep::Library {
            name: "local".into()
        })
    );
}

#[test]
fn a_projects_own_rev_is_locked_as_a_rev_and_no_release_stands_for_it() {
    // LIB-9, LIB-10: the project's own `rev` decides the library.
    let project = manifest(&format!(
        "[dependencies]\nfixed = {{ git = \"https://e.org/f\", rev = \"{}\" }}\n",
        commit('f')
    ));
    let mut lock = lock_of_rev(&project);
    assert_eq!(step(&lock, &project), Ok(()));
    // A release at the same address and commit is not that pin, though no manifest names a release.
    for at in ['f', 'e'] {
        lock.libraries[0].source = Source::Release {
            release: release("2026.1.1"),
            git: "https://e.org/f".into(),
            commit: commit(at),
        };
        assert_eq!(
            step(&lock, &project),
            Err(OutOfStep::Library {
                name: "fixed".into()
            })
        );
    }
    // Another commit as the `rev`, or another address.
    lock.libraries[0].source = Source::Rev {
        rev: commit('e'),
        git: "https://e.org/f".into(),
        commit: commit('e'),
    };
    assert_eq!(
        step(&lock, &project),
        Err(OutOfStep::Library {
            name: "fixed".into()
        })
    );
}

#[test]
fn a_row_that_no_manifest_names_is_out_of_step() {
    // LIB-1, LIB-9, LIB-10: no manifest can reach it.
    let extra = Library {
        name: "extra".into(),
        source: Source::Release {
            release: release("2026.1.1"),
            git: "https://e.org/e".into(),
            commit: commit('1'),
        },
        test: false,
    };
    // A project that names none, and a project that names others.
    let empty = manifest("source = [\"src\"]\n");
    let lock = Lock {
        dependencies: Default::default(),
        test_dependencies: Default::default(),
        libraries: vec![extra.clone()],
    };
    assert_eq!(
        check_in_step(Some(&lock), &empty, &BTreeMap::new()),
        Err(OutOfStep::Orphan {
            name: "extra".into()
        })
    );
    let (project, mut lock) = project_lock();
    lock.libraries.push(extra);
    assert_eq!(
        step(&lock, &project),
        Err(OutOfStep::Orphan {
            name: "extra".into()
        })
    );
}

/// The manifest of the library `name` with `dependencies` in its table.
fn library(name: &str, dependencies: &str) -> (String, Manifest) {
    let text = format!("[library]\nname = \"{name}\"\n[dependencies]\n{dependencies}");
    (name.to_owned(), manifest(&text))
}

/// A fetched library's row at `release` and commit `1`s.
fn row(name: &str, at: &str, test: bool) -> Library {
    Library {
        name: name.into(),
        source: Source::Release {
            release: release(at),
            git: format!("https://e.org/{name}"),
            commit: commit('1'),
        },
        test,
    }
}

#[test]
fn what_a_fetched_library_names_is_held_to_the_lock() {
    // LIB-3, LIB-9, LIB-10
    let a = "a = { git = \"https://e.org/a\", release = \"2026.1.1\" }\n";
    let b = "b = { git = \"https://e.org/b\", release = \"2026.1.2\" }\n";
    let project = manifest(&format!("[dependencies]\n{a}"));
    let lock = |rows: &[Library]| Lock::new(&project, rows.to_vec());
    let known = BTreeMap::from([library("a", b), library("b", "")]);
    let check = |rows: &[Library]| check_in_step(Some(&lock(rows)), &project, &known);
    let used = row("a", "2026.1.1", false);

    let good = [used.clone(), row("b", "2026.1.2", false)];
    assert_eq!(check(&good), Ok(()));
    // A later release than any names stays, as the project's own does.
    assert_eq!(check(&[used.clone(), row("b", "2026.1.3", false)]), Ok(()));
    let wrong = Err(OutOfStep::Library { name: "b".into() });
    assert_eq!(check(&[used.clone(), row("b", "2026.1.1", false)]), wrong);
    assert_eq!(check(&[used.clone(), row("b", "2026.1.2", true)]), wrong);
    assert_eq!(
        check(std::slice::from_ref(&used)),
        Err(OutOfStep::NoLibrary { name: "b".into() })
    );
    let extra = [
        used.clone(),
        row("b", "2026.1.2", false),
        row("c", "2026.1.1", true),
    ];
    let orphan = Err(OutOfStep::Orphan { name: "c".into() });
    assert_eq!(check(&extra), orphan);

    // Without the manifest of `a`, what it names cannot be told, and the
    // rows it may account for are left to the check that has it.
    let unread = |rows: &[Library]| check_in_step(Some(&lock(rows)), &project, &BTreeMap::new());
    assert_eq!(unread(&good), Ok(()));
    assert_eq!(unread(&extra), Ok(()));
}

#[test]
fn only_what_a_known_manifest_names_is_still_to_be_read() {
    // LIB-9, LIB-10: a row that nothing accounts for is never asked for.
    let a = "a = { git = \"https://e.org/a\", release = \"2026.1.1\" }\n";
    let t = "t = { git = \"https://e.org/t\", release = \"2026.1.1\" }\n";
    let b = "b = { git = \"https://e.org/b\", release = \"2026.1.1\" }\n";
    let project = manifest(&format!("[dependencies]\n{a}[test-dependencies]\n{t}"));
    let rows = [("a", false), ("b", false), ("t", true), ("x", true)]
        .map(|(name, test)| row(name, "2026.1.1", test));
    let lock = Lock::new(&project, rows.to_vec());
    let graph = LockGraph::new(&lock, &project).expect("as the project names");
    let unread = |known: &[(String, Manifest)], test: bool| {
        let known = known.iter().cloned().collect();
        graph
            .unread(&known, test)
            .map(|rows| rows.iter().map(|row| row.name.clone()).collect::<Vec<_>>())
    };
    assert_eq!(unread(&[], true), Ok(vec!["a".into(), "t".into()]));
    assert_eq!(unread(&[], false), Ok(vec!["a".into()]));
    let mut known = vec![library("a", b)];
    assert_eq!(unread(&known, true), Ok(vec!["b".into(), "t".into()]));
    known.push(library("b", ""));
    assert_eq!(unread(&known, false), Ok(Vec::new()));
    known.push(library("t", ""));
    let orphan = Err(OutOfStep::Orphan { name: "x".into() });
    assert_eq!(unread(&known, true), orphan);
}

#[test]
fn a_locked_library_that_names_the_project_is_out_of_step() {
    // LIB-9: `resolve` refuses it, so a lock from before the project had the
    // name is not kept.
    let a = "a = { git = \"https://e.org/a\", release = \"2026.1.1\" }\n";
    let b = "b = { git = \"https://e.org/b\", release = \"2026.1.1\" }\n";
    let known = BTreeMap::from([library("a", b), library("b", "")]);
    let rows = vec![row("a", "2026.1.1", false), row("b", "2026.1.1", false)];
    let check = |own: &str| {
        let project = manifest(&format!("{own}[dependencies]\n{a}"));
        check_in_step(Some(&Lock::new(&project, rows.clone())), &project, &known)
    };
    assert_eq!(check(""), Ok(()));
    assert_eq!(
        check("[library]\nname = \"b\"\n"),
        Err(OutOfStep::OwnLibrary {
            library: "a".into(),
            name: "b".into()
        })
    );
}

#[test]
fn a_test_mark_follows_what_reaches_the_library() {
    // LIB-10: `b` is named by the tests, and `a`, which is ordinary, uses it.
    let a = "a = { git = \"https://e.org/a\", release = \"2026.1.1\" }\n";
    let b = "b = { git = \"https://e.org/b\", release = \"2026.1.1\" }\n";
    let project = manifest(&format!("[dependencies]\n{a}[test-dependencies]\n{b}"));
    let check = |test: bool, uses: &str| {
        let rows = vec![row("a", "2026.1.1", false), row("b", "2026.1.1", test)];
        let known = BTreeMap::from([library("a", uses), library("b", "")]);
        check_in_step(Some(&Lock::new(&project, rows)), &project, &known)
    };
    let wrong = Err(OutOfStep::Library { name: "b".into() });
    assert_eq!(check(false, b), Ok(()));
    assert_eq!(check(true, b), wrong);
    assert_eq!(check(true, ""), Ok(()));
    assert_eq!(check(false, ""), wrong);
}

fn lock_of_rev(project: &Manifest) -> Lock {
    let libraries = resolve(project, |_, _| {
        let parsed = Manifest::parse(Path::new("/t/hgl.toml"), "[library]\nname = \"fixed\"\n")
            .expect("reads");
        Ok(Tree {
            manifest: parsed.manifest,
            commit: Some(commit('f')),
        })
    })
    .expect("resolves");
    Lock::new(project, libraries)
}

#[test]
fn a_lock_row_with_a_short_or_unlike_commit_is_refused_on_reading() {
    // LIB-7, LIB-10
    let err = |text: &str| {
        Lock::parse(Path::new("/p/hgl.lock"), text)
            .expect_err("refused")
            .to_string()
    };
    let row = |extra: &str| format!("[[library]]\nname = \"a\"\n{extra}\n");
    let g = "git = \"https://e.org/a\"";
    let c = commit('1');
    // A short commit, and a short rev.
    assert!(
        err(&row(&format!(
            "release = \"2026.1.1\"\n{g}\ncommit = \"abc\""
        )))
        .contains("`library[0].commit`")
    );
    assert!(
        err(&row(&format!("rev = \"abc\"\n{g}\ncommit = \"{c}\""))).contains("`library[0].rev`")
    );
    // A rev of one commit and a commit of another.
    let message = err(&row(&format!(
        "rev = \"{c}\"\n{g}\ncommit = \"{}\"",
        commit('2')
    )));
    assert!(message.contains("`library[0].commit`"), "{message}");
    // An address that begins with `-`.
    assert!(
        err(&row(&format!(
            "release = \"2026.1.1\"\ngit = \"--x\"\ncommit = \"{c}\""
        )))
        .contains("`library[0].git`")
    );
    // An empty address.
    let message = err(&row(&format!(
        "release = \"2026.1.1\"\ngit = \"\"\ncommit = \"{c}\""
    )));
    assert!(message.contains("`library[0].git`"), "{message}");
    let message = err(&row(&format!(
        "rev = \"{c}\"\ngit = \"\"\ncommit = \"{c}\""
    )));
    assert!(message.contains("`library[0].git`"), "{message}");
    // The same commit in another case is the one commit, held in lower case.
    let upper = commit('A');
    let lock = read(&row(&format!(
        "rev = \"{upper}\"\n{g}\ncommit = \"{}\"",
        commit('a')
    )));
    assert_eq!(
        lock.libraries[0].source,
        Source::Rev {
            rev: commit('a'),
            git: "https://e.org/a".into(),
            commit: commit('a')
        }
    );
}

#[test]
fn a_name_that_is_not_a_bare_key_round_trips() {
    // LIB-10: a key with a line break, a quote or a backslash is written as a one-line key.
    let name = "a\nb\"c\\d\te";
    let mut project = manifest("");
    project.dependencies.insert(
        name.into(),
        Requirement::Path {
            path: "../a\nb".into(),
        },
    );
    let lock = Lock::new(
        &project,
        vec![Library {
            name: name.into(),
            source: Source::Path {
                path: "../a\nb".into(),
                dependencies: project.dependencies.clone(),
            },
            test: false,
        }],
    );
    let text = lock.write();
    assert!(!text.contains("a\nb"), "{text}");
    assert_eq!(read(&text), lock);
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

/// LIB-9, LIB-10: each new manifest exposes only its successor, even
/// when the chain is reached through both dependency tables.
#[test]
fn a_chain_advances_one_lock_row_at_a_time() {
    let entry = |i| format!("lib{i} = {{ git = 'https://e.org/lib{i}', release = '2026.1.1' }}\n");
    let project = manifest(&format!(
        "[dependencies]\n{}[test-dependencies]\n{}",
        entry(0),
        entry(0)
    ));
    let rows = (0..50)
        .map(|i| row(&format!("lib{i}"), "2026.1.1", false))
        .collect();
    let lock = Lock::new(&project, rows);
    let graph = LockGraph::new(&lock, &project).unwrap();
    let mut known = BTreeMap::new();
    let mut frontier = graph.frontier(&known, true).unwrap();
    for i in 0..50 {
        assert_eq!(frontier.take_new(), [i]);
        let dependencies = if i == 49 { String::new() } else { entry(i + 1) };
        let (name, parsed) = library(&format!("lib{i}"), &dependencies);
        known.insert(name, parsed);
        frontier.advance(&known, &[i]).unwrap();
    }
    // Each table expands each loaded row once. Retracing every prefix
    // would expand 2 * (1 + ... + 50) rows.
    assert_eq!(graph.expansions.get(), 2 * 50);
    assert!(frontier.take_new().is_empty());
}
