//! Links below a folder's root: the judge follows one that stays in the
//! workspace, and refuses one that leads outside it.

use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};

use clap::Parser;

use super::*;

/// A workspace whose folder `demo` has a source, a file link and a directory
/// link, both to places inside it, and a directory beside the workspace.
struct Linked {
    directory: tempfile::TempDir,
}

impl Linked {
    fn new() -> crate::Result<Self> {
        let linked = Self {
            directory: tempfile::tempdir()?,
        };
        let root = linked.root();
        for directory in ["conformance", "demo", "shared/below", "../outside"] {
            fs::create_dir_all(root.join(directory))?;
        }
        fs::write(root.join("conformance/pack.toml"), PACK)?;
        fs::write(root.join("none.toml"), "")?;
        fs::write(root.join("rust.toml"), "")?;
        for (name, file) in [
            ("a", "demo/a.hgl"),
            ("b", "shared/b.hgl"),
            ("c", "shared/below/c.hgl"),
            ("d", "../outside/d.hgl"),
        ] {
            let text = format!("module demo\ntest {name} {{ assert true }}\n");
            fs::write(root.join(file), text)?;
        }
        symlink("../shared/b.hgl", root.join("demo/file.hgl"))?;
        symlink("../shared/below", root.join("demo/directory"))?;

        // What a run gives that follows both links.
        let mut record = "target hgraph\n".to_owned();
        let mut results = Vec::new();
        for (name, file) in [("a", "a.hgl"), ("c", "directory/c.hgl"), ("b", "file.hgl")] {
            let mut case = passed(&format!("demo::{name}"));
            case.site.place = Place {
                file: root.join("demo").join(file).display().to_string(),
                line: 2,
                column: 6,
            };
            results.push(case);
            record += &format!("test demo::{name}\neval 2\nended\npassed\n");
        }
        fs::write(root.join("results.json"), serde_json::to_vec(&results)?)?;
        fs::write(root.join("record.txt"), record)?;
        // In the place of `hgl`: it gives these files, and leaves `started`.
        crate::executable::publish_executable(
            &root.join("hgl"),
            "#!/bin/sh\ncd \"$(dirname \"$0\")\" || exit 9\n: > started\n\
              cp results.json \"$6\" && cp record.txt \"$8\"\n"
                .as_bytes(),
            fs::Permissions::from_mode(0o700),
        );
        Ok(linked)
    }

    /// The workspace's root. `outside` is beside it.
    fn root(&self) -> PathBuf {
        self.directory.path().join("workspace")
    }

    /// The exit status of `judge --target hgraph` with the arguments `more`.
    fn judge(&self, more: &[&str]) -> crate::Result<u8> {
        let root = self.root();
        let hgl = root.join("hgl");
        let mut arguments = vec!["tool", "judge", "--target", "hgraph"];
        arguments.extend(["--hgl", hgl.to_str().unwrap()]);
        arguments.extend(["--root", root.to_str().unwrap()]);
        arguments.extend(more);
        crate::run(crate::Arguments::try_parse_from(arguments)?.mode)
    }

    /// Adds the link `at` to `target`, and expects that the judge refuses it
    /// under the name `named` before it starts `hgl`.
    fn refuses(&self, target: &str, at: &str, named: &str) -> crate::Result<()> {
        let root = self.root();
        let link = root.join(at);
        symlink(target, &link)?;
        for more in [vec![], vec!["--write-expected"]] {
            let error = self.judge(&more).unwrap_err();
            assert!(error.is::<records::Unreadable>(), "{at}: {error}");
            assert_eq!(
                error.to_string(),
                format!(
                    "demo: the link {} leads outside the workspace",
                    root.join(named).display()
                )
            );
            assert!(!root.join("started").exists(), "{at}");
        }
        fs::remove_file(link)?;
        Ok(())
    }
}

#[test]
fn links_that_stay_inside_the_workspace_are_followed() -> crate::Result<()> {
    let linked = Linked::new()?;
    // A link to nothing is no source, wherever it points.
    symlink("../../outside/gone", linked.root().join("demo/.#lock.hgl"))?;
    assert_eq!(linked.judge(&["--write-expected"])?, 0);
    assert_eq!(linked.judge(&[])?, 0);
    Ok(())
}

#[test]
fn links_that_lead_outside_the_workspace_are_refused() -> crate::Result<()> {
    let linked = Linked::new()?;
    // So that only the link can be what is wrong.
    fs::write(linked.root().join("demo.txt"), "expected\n")?;
    linked.refuses("../../outside/d.hgl", "demo/out.hgl", "demo/out.hgl")?;
    linked.refuses("../../outside", "demo/out", "demo/out")?;
    // One that is reached through a link that stays inside.
    linked.refuses(
        "../../../outside/d.hgl",
        "shared/below/out.hgl",
        "demo/directory/out.hgl",
    )
}
