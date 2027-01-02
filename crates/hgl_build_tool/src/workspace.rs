//! The workspace's packages and targets, as Cargo gives them (#5379). A pack
//! carries them, for the tester has the sources and no Cargo.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde::{Deserialize, Serialize};

use crate::Result;

/// The copy in a pack, by its path in the tree.
const PACKED: &str = "target/debug/workspace.json";

/// What `cargo metadata` says of the workspace. Each path is absolute.
#[derive(Clone, Deserialize, Serialize)]
pub(crate) struct Workspace {
    /// Its members, in Cargo's order.
    pub(crate) packages: Vec<Package>,
}

/// A package of the workspace.
#[derive(Clone, Deserialize, Serialize)]
pub(crate) struct Package {
    /// The name that `cargo -p` takes.
    pub(crate) name: String,
    /// Its `Cargo.toml`.
    pub(crate) manifest_path: PathBuf,
    /// What its manifest names, for its tests and build script too.
    pub(crate) dependencies: Vec<Dependency>,
    /// The library, programs, tests, examples and benches, and the build script.
    pub(crate) targets: Vec<Target>,
}

/// A package that another one names, of any kind and for any platform.
#[derive(Clone, Deserialize, Serialize)]
pub(crate) struct Dependency {
    /// The folder of one in this repository. None for one from a registry.
    pub(crate) path: Option<PathBuf>,
    /// Cargo's kind: none for an ordinary dependency, or `build` or `dev`.
    #[serde(default)]
    pub(crate) kind: Option<String>,
}

/// What Cargo builds of a package.
#[derive(Clone, Deserialize, Serialize)]
pub(crate) struct Target {
    /// The name of what is built.
    pub(crate) name: String,
    /// Such as `lib`, `bin` or `test`. A library can be of several kinds.
    pub(crate) kind: Vec<String>,
    /// Whether `cargo test` builds its tests.
    pub(crate) test: bool,
    /// Whether `cargo test` runs its documentation tests.
    pub(crate) doctest: bool,
    /// The file that the compiler starts from.
    pub(crate) src_path: PathBuf,
}

impl Workspace {
    /// Ask Cargo for the workspace in `root`.
    pub(crate) fn of_cargo(root: &Path) -> Result<Self> {
        let metadata = crate::output(Command::new("cargo").current_dir(root).args([
            "metadata",
            "--locked",
            "--no-deps",
            "--format-version=1",
        ]))?;
        Ok(serde_json::from_slice(&metadata.stdout)?)
    }

    /// Put it into a pack's `tree`, with each path as it is from `root`.
    pub(crate) fn pack(&self, root: &Path, tree: &Path) -> Result<()> {
        let mut packed = self.clone();
        for path in packed.paths() {
            *path = path.strip_prefix(root)?.to_owned();
        }
        let file = tree.join(PACKED);
        fs::create_dir_all(file.parent().ok_or("missing pack directory")?)?;
        fs::write(file, serde_json::to_vec(&packed)?)?;
        Ok(())
    }

    /// The workspace of `tree`: a pack's own copy, or else from Cargo.
    #[cfg(test)]
    pub(crate) fn of_tree(tree: &Path) -> Result<Self> {
        let file = tree.join(PACKED);
        if !file.is_file() {
            return Self::of_cargo(tree);
        }
        let mut workspace: Self = serde_json::from_slice(&fs::read(file)?)?;
        for path in workspace.paths() {
            *path = tree.join(&*path);
        }
        Ok(workspace)
    }

    fn paths(&mut self) -> impl Iterator<Item = &mut PathBuf> {
        self.packages.iter_mut().flat_map(|package| {
            let dependencies = package.dependencies.iter_mut();
            let targets = package.targets.iter_mut();
            [&mut package.manifest_path]
                .into_iter()
                .chain(dependencies.filter_map(|dependency| dependency.path.as_mut()))
                .chain(targets.map(|target| &mut target.src_path))
        })
    }
}

impl Package {
    /// The folder of its manifest.
    pub(crate) fn folder(&self) -> Result<&Path> {
        let folder = self.manifest_path.parent();
        folder.ok_or_else(|| "missing crate directory".into())
    }

    /// The name that a pack gives the test program of `target`.
    pub(crate) fn program(&self, target: &Target) -> Result<String> {
        let [kind] = target.kind.as_slice() else {
            return Err("ambiguous Cargo target".into());
        };
        let folder = self.folder()?.file_name().and_then(|name| name.to_str());
        let folder = folder.ok_or("unknown package layout")?;
        Ok(format!("{folder}-{kind}-{}", target.name))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pack_has_the_workspace_at_its_own_place() -> Result<()> {
        let (root, tree) = (Path::new("/build/source"), tempfile::tempdir()?);
        let workspace = Workspace {
            packages: vec![Package {
                name: "hgl_one".into(),
                manifest_path: root.join("crates/one/Cargo.toml"),
                dependencies: vec![
                    Dependency {
                        path: None,
                        kind: None,
                    },
                    Dependency {
                        path: Some(root.join("crates/two")),
                        kind: Some("dev".into()),
                    },
                ],
                targets: vec![Target {
                    name: "hgl_one".into(),
                    kind: vec!["lib".into()],
                    test: true,
                    doctest: true,
                    src_path: root.join("crates/one/src/lib.rs"),
                }],
            }],
        };
        workspace.pack(root, tree.path())?;
        let found = Workspace::of_tree(tree.path())?;
        let [package] = found.packages.as_slice() else {
            return Err("one package".into());
        };
        assert_eq!(package.folder()?, tree.path().join("crates/one"));
        assert_eq!(package.dependencies[0].kind, None);
        let path = package.dependencies[1].path.as_deref();
        assert_eq!(path, Some(tree.path().join("crates/two").as_path()));
        assert_eq!(package.dependencies[1].kind.as_deref(), Some("dev"));
        let target = &package.targets[0];
        assert_eq!(target.src_path, tree.path().join("crates/one/src/lib.rs"));
        assert_eq!(package.program(target)?, "one-lib-hgl_one");
        Ok(())
    }
}
