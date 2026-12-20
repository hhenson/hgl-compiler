//! Which tree is used (LIB-3, LIB-9; item 7).

use std::path::PathBuf;

use super::{commit, manifest};
use crate::{Library, Manifest, Release, Requirement, STD_ADDRESS, Source, Tree, resolve};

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

#[test]
fn a_library_that_uses_libraries_is_refused() {
    // LIB-9
    let project = manifest("[dependencies]\nstd = \"2026.12.1\"\n");
    let err = resolve(&project, |_, _| {
        Ok(tree(
            "/t/std/hgl.toml",
            "[library]\nname = \"std\"\n[dependencies]\nx = { path = \"../x\" }\n",
            Some('1'),
        ))
    })
    .expect_err("refused");
    assert_eq!(
        err.to_string(),
        "/t/std/hgl.toml: `dependencies`: libraries that use libraries are not supported yet"
    );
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
