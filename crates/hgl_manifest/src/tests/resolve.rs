//! Which tree is used (LIB-3, LIB-9; item 7).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use super::{commit, manifest};
use crate::{
    Library, Lock, Manifest, Release, Requirement, STD_ADDRESS, Source, Tree, check_in_step,
    resolve,
};

fn release(text: &str) -> Release {
    Release::parse(text).expect("a release")
}

/// A library's tree with the manifest `text` and commit `digit`s.
fn tree(file: &str, text: &str, digit: Option<char>) -> Tree {
    let parsed = Manifest::parse(&PathBuf::from(file), text).expect("reads");
    Tree {
        manifest: parsed.manifest,
        commit: digit.map(commit),
    }
}

const STD_MANIFEST: &str = "source = [\"hgl\"]\n[library]\nname = \"std\"\n";

#[test]
fn each_library_is_given_with_its_release_rev_or_path_in_name_order() {
    // LIB-9
    let project = manifest(&format!(
        r#"
[dependencies]
std = "2026.12.1"
pricing = {{ git = "https://e.org/pricing", release = "2026.11.2" }}
fixed = {{ git = "https://e.org/fixed", rev = "{}" }}
local = {{ path = "../local" }}
"#,
        commit('f')
    ));
    let mut asked = Vec::new();
    let used = resolve(&project, |name, wanted| {
        asked.push((name.to_owned(), wanted.clone()));
        let file = format!("/trees/{name}/hgl.toml");
        let text = format!("[library]\nname = \"{name}\"\n");
        Ok(match name {
            "std" => tree(&file, STD_MANIFEST, Some('1')),
            "pricing" => tree(&file, &text, Some('2')),
            "fixed" => tree(&file, &text, Some('f')),
            _ => tree(&file, &text, None),
        })
    })
    .expect("resolves");
    let names: Vec<&str> = used.iter().map(|l| l.name.as_str()).collect();
    assert_eq!(names, ["fixed", "local", "pricing", "std"]);
    assert_eq!(
        used[0].source,
        Source::Rev {
            rev: commit('f'),
            git: "https://e.org/fixed".into(),
            commit: commit('f')
        }
    );
    assert_eq!(
        used[1].source,
        Source::Path {
            path: "../local".into(),
            dependencies: Default::default()
        }
    );
    assert_eq!(
        used[2].source,
        Source::Release {
            release: release("2026.11.2"),
            git: "https://e.org/pricing".into(),
            commit: commit('2')
        }
    );
    // std has no address in the manifest and gets the built-in one.
    assert_eq!(
        used[3].source,
        Source::Release {
            release: release("2026.12.1"),
            git: STD_ADDRESS.into(),
            commit: commit('1')
        }
    );
    assert!(used.iter().all(|l| !l.test));
    // A relative `path` is given from the project's directory (LIB-7).
    let local = asked.iter().find(|(n, _)| n == "local").expect("asked");
    assert_eq!(
        local.1,
        Requirement::Path {
            path: "/p/../local".into()
        }
    );
}

#[test]
fn a_library_reached_only_through_test_dependencies_is_marked() {
    // LIB-10
    let project = manifest(
        "[dependencies]\nstd = \"2026.12.1\"\n[test-dependencies]\nt = { path = \"../t\" }\nstd = \"2026.12.1\"\n",
    );
    let used = resolve(&project, |name, _| {
        let text = format!("[library]\nname = \"{name}\"\n");
        Ok(tree("/t/hgl.toml", &text, Some('1')))
    })
    .expect("resolves");
    assert_eq!(
        used.iter()
            .map(|l| (l.name.as_str(), l.test))
            .collect::<Vec<_>>(),
        [("std", false), ("t", true)]
    );
}

#[test]
fn two_releases_in_the_two_tables_use_the_greater() {
    // LIB-3
    for (ordinary, test) in [("2026.12.9", "2026.12.10"), ("2026.12.10", "2026.12.9")] {
        let project = manifest(&format!(
            "[dependencies]\nstd = \"{ordinary}\"\n[test-dependencies]\nstd = \"{test}\"\n"
        ));
        let used = resolve(&project, |_, _| {
            Ok(tree("/t/hgl.toml", STD_MANIFEST, Some('1')))
        })
        .expect("resolves");
        let Source::Release { release: r, .. } = &used[0].source else {
            panic!("a release")
        };
        assert_eq!(*r, release("2026.12.10"));
        assert!(!used[0].test);
    }
}

/// The trees that can be had, by library and by release or `path`: the text
/// of each one's `[dependencies]`.
type Trees<'a> = BTreeMap<(&'a str, &'a str), String>;

/// An entry for `name` at its own address.
fn at(name: &str, release: &str) -> String {
    format!("{name} = {{ git = \"https://e.org/{name}\", release = \"{release}\" }}\n")
}

/// Resolves `project` from `trees`. Gives the libraries or the refusal, and
/// each tree that was asked for, in order.
fn build(project: &str, trees: &Trees) -> (Result<Vec<Library>, String>, Vec<String>) {
    let mut asked = Vec::new();
    let used = resolve(&manifest(project), |name, wanted| {
        let (version, fetched) = match wanted {
            Requirement::Release { release, .. } => (release.to_string(), true),
            Requirement::Rev { rev, .. } => (rev.clone(), true),
            Requirement::Path { path } => (path.display().to_string(), false),
        };
        asked.push(format!("{name} {version}"));
        let dependencies = trees
            .get(&(name, version.as_str()))
            .ok_or_else(|| format!("no tree of {name} {version}"))?;
        let text = format!("[library]\nname = \"{name}\"\n[dependencies]\n{dependencies}");
        let mut found = tree(&format!("/trees/{name}/hgl.toml"), &text, None);
        found.commit = match wanted {
            Requirement::Rev { rev, .. } => Some(rev.clone()),
            _ => fetched.then(|| commit('1')),
        };
        Ok(found)
    });
    (used.map_err(|error| error.to_string()), asked)
}

/// Each library as `NAME VERSION`, with `test` after one only tests reach.
fn listed(used: &[Library]) -> Vec<String> {
    used.iter()
        .map(|library| {
            let version = match &library.source {
                Source::Release { release, .. } => release.to_string(),
                Source::Rev { rev, .. } => rev.clone(),
                Source::Path { path, .. } => path.display().to_string(),
            };
            let test = if library.test { " test" } else { "" };
            format!("{} {version}{test}", library.name)
        })
        .collect()
}

#[test]
fn the_greatest_release_named_anywhere_is_used() {
    // LIB-3, LIB-9: A1 is not used, and the C2 it names still counts.
    let (one, two) = ("2026.1.1", "2026.1.2");
    let trees = Trees::from([
        (("a", one), at("c", two)),
        (("a", two), at("c", one)),
        (("b", one), at("a", two)),
        (("c", one), String::new()),
        (("c", two), String::new()),
    ]);
    let entries = [at("a", one), at("b", one)];
    let project = format!("[dependencies]\n{}", entries.concat());
    let (used, asked) = build(&project, &trees);
    let wanted = ["a 2026.1.2", "b 2026.1.1", "c 2026.1.2"];
    assert_eq!(listed(&used.expect("resolves")), wanted);
    // Each tree is asked for once.
    let mut distinct = asked.clone();
    distinct.sort();
    distinct.dedup();
    assert_eq!(distinct.len(), asked.len(), "{asked:?}");
    assert_eq!(asked.len(), 5, "{asked:?}");
}

#[test]
fn a_library_that_only_an_unused_release_names_is_left_out() {
    // LIB-9, LIB-10: no manifest of the build names `old`.
    let (one, two) = ("2026.1.1", "2026.1.2");
    let trees = Trees::from([
        (("a", one), at("old", one)),
        (("a", two), String::new()),
        (("b", one), at("a", two)),
        (("old", one), String::new()),
    ]);
    let project = format!("[dependencies]\n{}{}", at("a", one), at("b", one));
    let (used, _) = build(&project, &trees);
    assert_eq!(
        listed(&used.expect("resolves")),
        ["a 2026.1.2", "b 2026.1.1"]
    );
}

#[test]
fn libraries_that_name_each_other_resolve() {
    // LIB-9: each tree is read once, so a circle ends.
    let one = "2026.1.1";
    let trees = Trees::from([(("a", one), at("b", one)), (("b", one), at("a", one))]);
    let (used, asked) = build(&format!("[dependencies]\n{}", at("a", one)), &trees);
    assert_eq!(
        listed(&used.expect("resolves")),
        ["a 2026.1.1", "b 2026.1.1"]
    );
    assert_eq!(asked.len(), 2);
}

#[test]
fn the_projects_own_rev_or_path_decides() {
    // LIB-9: whatever the libraries name, a conflict among them included.
    let one = "2026.1.1";
    let rev = commit('f');
    let trees = Trees::from([
        (("a", one), at("c", "2026.1.9")),
        (
            ("b", one),
            "c = { git = \"https://e.org/fork\", release = \"2026.1.1\" }\n".into(),
        ),
        (("c", rev.as_str()), String::new()),
        (("c", "/p/../c"), String::new()),
    ]);
    for (entry, wanted) in [
        (
            format!("c = {{ git = \"https://e.org/c\", rev = \"{rev}\" }}\n"),
            format!("c {rev}"),
        ),
        ("c = { path = \"../c\" }\n".to_owned(), "c ../c".to_owned()),
    ] {
        let project = format!("[dependencies]\n{}{}{entry}", at("a", one), at("b", one));
        let (used, asked) = build(&project, &trees);
        assert_eq!(listed(&used.expect("resolves"))[2], wanted);
        assert_eq!(asked.len(), 3, "{asked:?}");
        // Named by the tests alone, it decides too, and is no test library.
        let project = format!(
            "[dependencies]\n{}{}[test-dependencies]\n{entry}",
            at("a", one),
            at("b", one)
        );
        assert_eq!(
            listed(&build(&project, &trees).0.expect("resolves"))[2],
            wanted
        );
    }
    // A release of the project's own is a minimum.
    let trees = Trees::from([
        (("a", one), at("c", "2026.1.9")),
        (("c", one), String::new()),
        (("c", "2026.1.9"), String::new()),
    ]);
    let project = format!("[dependencies]\n{}{}", at("a", one), at("c", one));
    let (used, _) = build(&project, &trees);
    assert_eq!(listed(&used.expect("resolves"))[1], "c 2026.1.9");
}

#[test]
fn entries_that_one_tree_cannot_serve_are_refused_naming_both() {
    // LIB-9
    let one = "2026.1.1";
    let fork = "c = { git = \"https://e.org/fork\", release = \"2026.1.1\" }\n";
    let rev = |digit| {
        format!(
            "c = {{ git = \"https://e.org/c\", rev = \"{}\" }}\n",
            commit(digit)
        )
    };
    let (release, e, f) = (at("c", one), rev('e'), rev('f'));
    let (release, e, f) = (release.as_str(), e.as_str(), f.as_str());
    for (first, second) in [(release, fork), (release, f), (e, f)] {
        let trees = Trees::from([(("a", one), first.into()), (("b", one), second.into())]);
        let project = format!("[dependencies]\n{}{}", at("a", one), at("b", one));
        let error = build(&project, &trees).0.expect_err("refused");
        for part in [
            "/trees/b/hgl.toml: `dependencies.c`",
            "/trees/a/hgl.toml",
            "`rev` or a `path` in /p/hgl.toml",
        ] {
            assert!(error.contains(part), "{error}");
        }
    }
    // One commit, named twice, is no conflict.
    let pinned = commit('f');
    let trees = Trees::from([
        (("a", one), f.into()),
        (("b", one), f.into()),
        (("c", pinned.as_str()), String::new()),
    ]);
    let project = format!("[dependencies]\n{}{}", at("a", one), at("b", one));
    assert!(build(&project, &trees).0.is_ok());
}

#[test]
fn a_library_that_only_the_tests_reach_is_marked_through_others() {
    // LIB-10: `shared` is reached both ways, and `deep` by the tests only.
    let one = "2026.1.1";
    let trees = Trees::from([
        (("a", one), at("shared", one)),
        (
            ("t", one),
            [at("deep", one), at("shared", "2026.1.2")].concat(),
        ),
        (("deep", one), String::new()),
        (("shared", one), String::new()),
        (("shared", "2026.1.2"), String::new()),
    ]);
    let project = format!(
        "[dependencies]\n{}[test-dependencies]\n{}",
        at("a", one),
        at("t", one)
    );
    assert_eq!(
        listed(&build(&project, &trees).0.expect("resolves")),
        [
            "a 2026.1.1",
            "deep 2026.1.1 test",
            "shared 2026.1.2",
            "t 2026.1.1 test"
        ]
    );
}

#[test]
fn a_directory_a_path_library_names_starts_at_that_library() {
    // LIB-7, LIB-10
    let trees = Trees::from([
        (("a", "/p/libs/a"), "c = { path = \"../c\" }\n".to_owned()),
        (("c", "/p/libs/a/../c"), "d = { path = \"d\" }\n".to_owned()),
        (("d", "/p/libs/a/../c/d"), String::new()),
    ]);
    let (used, _) = build("[dependencies]\na = { path = \"libs/a\" }\n", &trees);
    assert_eq!(
        listed(&used.expect("resolves")),
        ["a libs/a", "c libs/a/../c", "d libs/a/../c/d"]
    );
}

#[test]
fn two_ways_to_one_directory_are_one_library() {
    // LIB-9: `a` and `b` name the same tree by unlike paths.
    let dir = tempfile::tempdir().expect("a temporary directory");
    for (name, dependencies) in [
        ("a", "c = { path = \"../c\" }\n"),
        ("b", "c = { path = \"../c/.\" }\n"),
        ("c", ""),
    ] {
        let library = dir.path().join(name);
        std::fs::create_dir(&library).unwrap();
        let text = format!("[library]\nname = \"{name}\"\n[dependencies]\n{dependencies}");
        std::fs::write(library.join("hgl.toml"), text).unwrap();
    }
    let text = "[dependencies]\na = { path = \"a\" }\nb = { path = \"b\" }\n";
    let project = Manifest::parse_project(&dir.path().join("hgl.toml"), text)
        .unwrap()
        .manifest;
    let used = resolve(&project, |_, wanted| {
        let Requirement::Path { path } = wanted else {
            panic!("a path");
        };
        let parsed = Manifest::read(&path.join("hgl.toml")).map_err(|error| error.to_string())?;
        Ok(Tree {
            manifest: parsed.manifest,
            commit: None,
        })
    })
    .expect("resolves");
    assert_eq!(listed(&used), ["a a", "b b", "c a/../c"]);
}

#[test]
fn a_fetched_library_that_names_a_local_directory_is_refused() {
    // LIB-7, LIB-9: beside its tree in the cache there is no such directory.
    let one = "2026.1.1";
    for entry in [
        "x = { path = \"../x\" }\n",
        "x = { git = \"../x\", release = \"2026.1.1\" }\n",
    ] {
        let trees = Trees::from([(("a", one), entry.to_owned())]);
        let project = format!("[dependencies]\n{}", at("a", one));
        let error = build(&project, &trees).0.expect_err("refused");
        assert!(
            error.starts_with("/trees/a/hgl.toml: `dependencies.x`: names a local directory"),
            "{error}"
        );
    }
}

#[test]
fn a_library_that_names_the_project_is_refused() {
    // LIB-9: which tree serves the project's modules is not settled.
    let one = "2026.1.1";
    let trees = Trees::from([(("a", one), at("mine", one))]);
    let project = format!(
        "[library]\nname = \"mine\"\n[dependencies]\n{}",
        at("a", one)
    );
    let error = build(&project, &trees).0.expect_err("refused");
    assert!(error.contains("`dependencies.mine`"), "{error}");
}

#[test]
fn both_releases_the_two_tables_name_count_with_what_they_name() {
    // LIB-3, LIB-9: as when a library names the other one.
    let (one, two) = ("2026.1.1", "2026.1.2");
    let trees = Trees::from([
        (("a", one), at("c", two)),
        (("a", two), at("c", one)),
        (("c", one), String::new()),
        (("c", two), String::new()),
    ]);
    for (ordinary, test) in [(one, two), (two, one)] {
        let project = format!(
            "[dependencies]\n{}[test-dependencies]\n{}",
            at("a", ordinary),
            at("a", test)
        );
        let (used, asked) = build(&project, &trees);
        assert_eq!(
            listed(&used.expect("resolves")),
            ["a 2026.1.2", "c 2026.1.2"]
        );
        assert_eq!(asked.len(), 4, "{asked:?}");
    }
}

#[test]
fn an_address_moved_to_the_project_is_read_back_as_a_directory() {
    // LIB-7, LIB-10: neither an option nor a host, whatever the library's
    // directory is called.
    let git = "c = { git = \"../rates\", release = \"2026.1.1\" }\n";
    for (directory, address) in [
        ("libs/a", "libs/a/../rates"),
        ("-vendor", "./-vendor/../rates"),
        ("libs:a", "./libs:a/../rates"),
        ("libs://a", "./libs://a/../rates"),
    ] {
        let path = format!("/p/{directory}");
        let trees = Trees::from([
            (("a", path.as_str()), git.to_owned()),
            (("c", "2026.1.1"), String::new()),
        ]);
        let text = format!("[dependencies]\na = {{ path = \"{directory}\" }}\n");
        let used = build(&text, &trees).0.expect("resolves");
        let Source::Release { git: held, .. } = &used[1].source else {
            panic!("a release");
        };
        assert_eq!(held, address);
        assert!(!crate::is_remote(held));
        let project = manifest(&text);
        let lock = Lock::new(&project, used);
        let (read, _) = Lock::parse(Path::new("/p/hgl.lock"), &lock.write()).expect("reads");
        assert_eq!(read, lock);
        let known = ["a", "c"].map(|name| {
            let entry = if name == "a" { git } else { "" };
            let text = format!("[library]\nname = \"{name}\"\n[dependencies]\n{entry}");
            (name.to_owned(), manifest(&text))
        });
        assert_eq!(check_in_step(Some(&read), &project, &known.into()), Ok(()));
    }
}

#[test]
fn a_library_with_test_dependencies_only_is_used() {
    // LIB-9: its `[test-dependencies]` are read and not used.
    let project = manifest("[dependencies]\nstd = \"2026.12.1\"\n");
    let used = resolve(&project, |_, _| {
        Ok(tree(
            "/t/std/hgl.toml",
            "[library]\nname = \"std\"\n[test-dependencies]\nx = { path = \"../x\" }\n",
            Some('1'),
        ))
    })
    .expect("resolves");
    assert_eq!(used.len(), 1);
}

#[test]
fn a_library_named_other_than_its_entry_is_refused() {
    // LIB-7
    let project = manifest("[dependencies]\nstd = \"2026.12.1\"\n");
    let err = resolve(&project, |_, _| {
        Ok(tree(
            "/t/hgl.toml",
            "[library]\nname = \"other\"\n",
            Some('1'),
        ))
    })
    .expect_err("refused");
    assert!(err.to_string().contains("`library.name`"), "{err}");
    let err = resolve(&project, |_, _| {
        Ok(tree("/t/hgl.toml", "source = []\n", Some('1')))
    })
    .expect_err("refused");
    assert!(err.to_string().contains("`library`"), "{err}");
}

#[test]
fn a_tree_that_cannot_be_had_is_refused_naming_the_entry() {
    // LIB-9
    let project = manifest("[dependencies]\nstd = \"2026.12.1\"\n");
    let err = resolve(&project, |_, _| Err("no such tag".to_owned())).expect_err("refused");
    assert_eq!(
        err.to_string(),
        "/p/hgl.toml: `dependencies.std`: no such tag"
    );
}

#[test]
fn a_release_needs_the_commit_of_its_tree() {
    // LIB-9
    let project = manifest("[dependencies]\nstd = \"2026.12.1\"\n");
    let err =
        resolve(&project, |_, _| Ok(tree("/t/hgl.toml", STD_MANIFEST, None))).expect_err("refused");
    assert!(err.message.contains("no commit"), "{err}");
}

#[test]
fn a_path_library_keeps_its_own_dependencies_in_its_lock_entry() {
    // LIB-10
    let project = manifest("[dependencies]\nlocal = { path = \"../local\" }\n");
    let used: Vec<Library> = resolve(&project, |_, _| {
        Ok(tree("/l/hgl.toml", "[library]\nname = \"local\"\n", None))
    })
    .expect("resolves");
    assert_eq!(
        used[0].source,
        Source::Path {
            path: "../local".into(),
            dependencies: Default::default()
        }
    );
}

#[test]
fn a_rev_needs_a_tree_at_that_commit() {
    // LIB-7, LIB-10
    let project = manifest(&format!(
        "[dependencies]\nfixed = {{ git = \"https://e.org/f\", rev = \"{}\" }}\n",
        commit('f')
    ));
    let text = "[library]\nname = \"fixed\"\n";
    let used =
        resolve(&project, |_, _| Ok(tree("/t/hgl.toml", text, Some('F')))).expect("resolves");
    assert_eq!(
        used[0].source,
        Source::Rev {
            rev: commit('f'),
            git: "https://e.org/f".into(),
            commit: commit('f')
        }
    );
    let err =
        resolve(&project, |_, _| Ok(tree("/t/hgl.toml", text, Some('e')))).expect_err("refused");
    assert!(err.to_string().contains("`dependencies.fixed`"), "{err}");
    // No commit from the caller: the rev is the commit.
    assert!(resolve(&project, |_, _| Ok(tree("/t/hgl.toml", text, None))).is_ok());
}

#[test]
fn a_commit_that_is_not_a_whole_id_is_refused() {
    // LIB-7
    let project = manifest("[dependencies]\nstd = \"2026.12.1\"\n");
    let mut short = tree("/t/hgl.toml", STD_MANIFEST, None);
    short.commit = Some("abc".into());
    let err = resolve(&project, |_, _| Ok(short.clone())).expect_err("refused");
    assert!(
        err.to_string().contains("`dependencies.std`") && err.message.contains("commit"),
        "{err}"
    );
}

#[test]
fn the_projects_two_tables_are_checked_in_resolve_but_a_librarys_are_not() {
    // LIB-9
    let text =
        "[dependencies]\nx = { path = \"../x\" }\n[test-dependencies]\nx = { path = \"../y\" }\n";
    // As the project's: refused, with both keys.
    let project = Manifest::parse(&PathBuf::from("/p/hgl.toml"), text)
        .expect("reads")
        .manifest;
    let err =
        resolve(&project, |_, _| unreachable!("refused before any lookup")).expect_err("refused");
    assert!(err.to_string().contains("`test-dependencies.x`"), "{err}");
    // As a library's: its own tests' entry is not compared, and not used.
    let lib_text = format!("[library]\nname = \"local\"\n{text}");
    let project = manifest("[dependencies]\nlocal = { path = \"../local\" }\n");
    let used = resolve(&project, |name, _| {
        Ok(match name {
            "local" => tree("/local/hgl.toml", &lib_text, None),
            _ => tree("/x/hgl.toml", "[library]\nname = \"x\"\n", None),
        })
    })
    .expect("resolves");
    assert_eq!(used.len(), 2);
    assert!(
        matches!(&used[1].source, Source::Path { path, .. } if path == Path::new("../local/../x"))
    );
}
