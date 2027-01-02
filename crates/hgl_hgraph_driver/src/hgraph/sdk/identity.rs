//! Which hgraph this `hgl` writes C++ for, and whether an SDK's stamp,
//! `hgl-sdk.txt`, says that it is of that one ([`check_sdk_tag`]).

use std::path::Path;

use hgl_stamp_and_path::Stamp;

use super::choice::Variables;

/// The hgraph tag this `hgl` writes C++ for (`HGRAPH_TAG`).
pub(super) const HGRAPH_TAG: &str = env!("HGL_HGRAPH_TAG");

/// The commit [`HGRAPH_TAG`] is locked to (`HGRAPH_COMMIT`): an SDK of the
/// tag built from another commit is not this `hgl`'s.
pub(super) const HGRAPH_COMMIT: &str = env!("HGL_HGRAPH_COMMIT");

/// The variable that allows `build`, `test` and `run` to continue when
/// the resolved SDK's `hgl-sdk.txt` tag is missing or differs from
/// [`HGRAPH_TAG`], or its commit from [`HGRAPH_COMMIT`].
pub(super) const ALLOW_TAG_MISMATCH: &str = "HGL_HGRAPH_ALLOW_TAG_MISMATCH";

/// Whether `variables` enables [`ALLOW_TAG_MISMATCH`].
pub(super) fn allows_tag_mismatch(variables: Variables) -> bool {
    variables(ALLOW_TAG_MISMATCH).is_some_and(|value| !value.is_empty() && value != "0")
}

/// Refuse a missing or mismatched SDK identity, or warn under the explicit override.
pub(super) fn check_sdk_tag(
    sdk: &Path,
    stamp: &std::io::Result<Stamp>,
    allow_mismatch: bool,
) -> Result<Option<String>, String> {
    let problem = match stamp {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            "holds no `hgl-sdk.txt`".into()
        }
        Err(error) => format!("cannot read `hgl-sdk.txt` ({error})"),
        Ok(stamp) => match (stamp.value("tag"), stamp.value("commit")) {
            (Some(HGRAPH_TAG), Some(HGRAPH_COMMIT)) => return Ok(None),
            (Some(HGRAPH_TAG), commit) => format!(
                "is hgraph {HGRAPH_TAG} at {}",
                commit.unwrap_or("no one commit").escape_debug()
            ),
            (Some(tag), _) => format!("is hgraph {}'s", tag.escape_debug()),
            (None, _) => "has no one `tag` line in `hgl-sdk.txt`".to_string(),
        },
    };
    let reason = format!(
        "the hgraph SDK in {} {problem}, and this hgl writes for hgraph {HGRAPH_TAG} at {HGRAPH_COMMIT}",
        sdk.display()
    );
    if allow_mismatch {
        Ok(Some(format!(
            "{reason} (continuing because {ALLOW_TAG_MISMATCH} is set)"
        )))
    } else {
        Err(format!(
            "{reason}: set {ALLOW_TAG_MISMATCH}=1 to continue anyway"
        ))
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::Path;

    use super::super::choice::Build;
    use super::super::fixtures::{chosen_with, lay_out_debug, real, release};
    use super::{HGRAPH_COMMIT, HGRAPH_TAG};

    #[cfg(unix)]
    #[test]
    fn an_sdk_with_another_missing_or_empty_tag_is_refused_unless_overridden() {
        let bundle = release(None);
        let own = release(None);
        let sdk = own.path().join("libexec/hgraph-sdk");
        let deps = own.path().join("libexec/hgraph-deps");
        let mismatched = "0.0.1";

        // HGL_HGRAPH_SDK with another tag stops and names both tags, the
        // SDK path, and the override variable.
        fs::write(sdk.join("hgl-sdk.txt"), format!("tag={mismatched}\n")).unwrap();
        let error = chosen_with(
            false,
            &[("HGL_HGRAPH_SDK", &sdk), ("HGL_HGRAPH_DEPS", &deps)],
            None,
        )
        .unwrap_err();
        assert!(error.contains(mismatched), "{error}");
        assert!(error.contains(HGRAPH_TAG), "{error}");
        assert!(
            error.contains(&real(sdk.clone()).display().to_string()),
            "{error}"
        );
        assert!(error.contains(super::ALLOW_TAG_MISMATCH), "{error}");

        // Setting the override to empty or "0" does not override the check.
        for off in [Path::new(""), Path::new("0")] {
            let error = chosen_with(
                false,
                &[
                    ("HGL_HGRAPH_SDK", &sdk),
                    ("HGL_HGRAPH_DEPS", &deps),
                    (super::ALLOW_TAG_MISMATCH, off),
                ],
                None,
            )
            .unwrap_err();
            assert!(error.contains(mismatched), "{error}");
        }

        // With the override set, choose succeeds with a warning naming both tags.
        let allowed = chosen_with(
            false,
            &[
                ("HGL_HGRAPH_SDK", &sdk),
                ("HGL_HGRAPH_DEPS", &deps),
                (super::ALLOW_TAG_MISMATCH, Path::new("1")),
            ],
            None,
        )
        .unwrap();
        let warning = allowed.tag_mismatch.unwrap();
        assert!(warning.contains(mismatched), "{warning}");
        assert!(warning.contains(HGRAPH_TAG), "{warning}");
        assert!(
            warning.contains(&real(sdk.clone()).display().to_string()),
            "{warning}"
        );

        // An SDK with no `tag` line or no `hgl-sdk.txt` stops the same way.
        fs::write(sdk.join("hgl-sdk.txt"), "commit=abc\n").unwrap();
        let no_tag = chosen_with(
            false,
            &[("HGL_HGRAPH_SDK", &sdk), ("HGL_HGRAPH_DEPS", &deps)],
            None,
        )
        .unwrap_err();
        assert!(
            no_tag.contains("has no one `tag` line in `hgl-sdk.txt`"),
            "{no_tag}"
        );
        assert!(no_tag.contains(HGRAPH_TAG), "{no_tag}");
        assert!(no_tag.contains(super::ALLOW_TAG_MISMATCH), "{no_tag}");

        fs::remove_file(sdk.join("hgl-sdk.txt")).unwrap();
        let no_file = chosen_with(
            false,
            &[("HGL_HGRAPH_SDK", &sdk), ("HGL_HGRAPH_DEPS", &deps)],
            None,
        )
        .unwrap_err();
        assert!(no_file.contains("holds no `hgl-sdk.txt`"), "{no_file}");
        assert!(no_file.contains(HGRAPH_TAG), "{no_file}");
        assert!(no_file.contains(super::ALLOW_TAG_MISMATCH), "{no_file}");

        // A stub directory with `hgl-sdk.txt` alone reaches the tag check.
        let stub = tempfile::tempdir().unwrap();
        fs::write(
            stub.path().join("hgl-sdk.txt"),
            format!("tag={mismatched}\n"),
        )
        .unwrap();
        let stub_err = chosen_with(false, &[("HGL_HGRAPH_SDK", stub.path())], None).unwrap_err();
        assert!(stub_err.contains(mismatched), "{stub_err}");
        assert!(stub_err.contains(HGRAPH_TAG), "{stub_err}");

        // A bundled SDK with another tag stops too, and passes with override.
        let bundled_sdk = bundle.path().join("libexec/hgraph-sdk");
        fs::write(
            bundled_sdk.join("hgl-sdk.txt"),
            format!("tag={mismatched}\n"),
        )
        .unwrap();
        let bundled_err = chosen_with(false, &[], Some(bundle.path())).unwrap_err();
        assert!(bundled_err.contains(mismatched), "{bundled_err}");
        assert!(bundled_err.contains(HGRAPH_TAG), "{bundled_err}");
        let bundled_ok = chosen_with(
            false,
            &[(super::ALLOW_TAG_MISMATCH, Path::new("1"))],
            Some(bundle.path()),
        )
        .unwrap();
        assert!(bundled_ok.tag_mismatch.is_some());

        // `HGL_HGRAPH_DEBUG` of another tag stops unless overridden.
        let debug_dir = tempfile::tempdir().unwrap();
        lay_out_debug(debug_dir.path(), mismatched);
        let debug_err = chosen_with(
            true,
            &[("HGL_HGRAPH_DEBUG", debug_dir.path())],
            Some(bundle.path()),
        )
        .unwrap_err();
        assert!(debug_err.contains(mismatched), "{debug_err}");
        assert!(debug_err.contains(HGRAPH_TAG), "{debug_err}");
        let debug_ok = chosen_with(
            true,
            &[
                ("HGL_HGRAPH_DEBUG", debug_dir.path()),
                (super::ALLOW_TAG_MISMATCH, Path::new("1")),
            ],
            Some(bundle.path()),
        )
        .unwrap();
        assert_eq!(debug_ok.build, Build::Debug);
        assert!(debug_ok.tag_mismatch.is_some());
    }

    #[cfg(unix)]
    #[test]
    fn a_package_of_another_hgraph_is_not_taken() {
        let bundle = release(Some("0.0.1"));
        let hgraph = chosen_with(true, &[], Some(bundle.path())).unwrap();
        assert_eq!(hgraph.build, Build::Optimised);
        assert!(
            hgraph.said().ends_with(&format!(
                "are hgraph 0.0.1 at {HGRAPH_COMMIT}, and this hgl writes for hgraph {HGRAPH_TAG} \
                 at {HGRAPH_COMMIT}"
            )),
            "{}",
            hgraph.said()
        );
    }

    /// A commit of hgraph's tag other than the one `HGRAPH_COMMIT` locks it
    /// to: that of the release before, which an SDK cached under the tag
    /// may have been built from.
    #[cfg(unix)]
    const OTHER_COMMIT: &str = "07ec1072b4e9cd2ba3a74f4ebf93c3c286e2d274";

    #[cfg(unix)]
    #[test]
    fn a_package_of_the_tag_at_another_commit_is_not_taken() {
        let bundle = release(Some(HGRAPH_TAG));
        let stamp = bundle
            .path()
            .join("libexec/hgraph-debug/hgraph-sdk/hgl-sdk.txt");
        fs::write(
            &stamp,
            format!("tag={HGRAPH_TAG}\ncommit={OTHER_COMMIT}\nbuild-type=Debug\n"),
        )
        .unwrap();
        let hgraph = chosen_with(true, &[], Some(bundle.path())).unwrap();
        assert_eq!(hgraph.build, Build::Optimised);
        assert!(
            hgraph.said().ends_with(&format!(
                "are hgraph {HGRAPH_TAG} at {OTHER_COMMIT}, and this hgl writes for hgraph \
                 {HGRAPH_TAG} at {HGRAPH_COMMIT}"
            )),
            "{}",
            hgraph.said()
        );
    }

    #[cfg(unix)]
    #[test]
    fn an_sdk_of_the_tag_at_another_or_no_commit_is_refused_unless_overridden() {
        let bundle = release(None);
        let own = release(None);
        let sdk = own.path().join("libexec/hgraph-sdk");
        let deps = own.path().join("libexec/hgraph-deps");
        let named = [
            ("HGL_HGRAPH_SDK", sdk.as_path()),
            ("HGL_HGRAPH_DEPS", deps.as_path()),
        ];

        // HGL_HGRAPH_SDK of the tag at another commit, or at none, stops and
        // names both identities and the override variable.
        for (stamp, said) in [
            (
                format!("tag={HGRAPH_TAG}\ncommit={OTHER_COMMIT}\narrow=off\n"),
                OTHER_COMMIT,
            ),
            (format!("tag={HGRAPH_TAG}\narrow=off\n"), "no one commit"),
        ] {
            fs::write(sdk.join("hgl-sdk.txt"), stamp).unwrap();
            let error = chosen_with(false, &named, None).unwrap_err();
            assert!(
                error.contains(&format!("is hgraph {HGRAPH_TAG} at {said}")),
                "{error}"
            );
            assert!(error.contains(HGRAPH_COMMIT), "{error}");
            assert!(error.contains(super::ALLOW_TAG_MISMATCH), "{error}");
        }
        let mut allowed = named.to_vec();
        allowed.push((super::ALLOW_TAG_MISMATCH, Path::new("1")));
        let warning = chosen_with(false, &allowed, None)
            .unwrap()
            .tag_mismatch
            .unwrap();
        assert!(warning.contains(HGRAPH_COMMIT), "{warning}");

        // The bundled SDK at another commit stops the same way.
        fs::write(
            bundle.path().join("libexec/hgraph-sdk/hgl-sdk.txt"),
            format!("tag={HGRAPH_TAG}\ncommit={OTHER_COMMIT}\n"),
        )
        .unwrap();
        let bundled = chosen_with(false, &[], Some(bundle.path())).unwrap_err();
        assert!(bundled.contains(OTHER_COMMIT), "{bundled}");

        // As does `HGL_HGRAPH_DEBUG` naming a Debug SDK at another commit.
        let debug_dir = tempfile::tempdir().unwrap();
        lay_out_debug(debug_dir.path(), HGRAPH_TAG);
        fs::write(
            debug_dir.path().join("hgraph-sdk/hgl-sdk.txt"),
            format!("tag={HGRAPH_TAG}\ncommit={OTHER_COMMIT}\nbuild-type=Debug\n"),
        )
        .unwrap();
        let debug = chosen_with(true, &[("HGL_HGRAPH_DEBUG", debug_dir.path())], None).unwrap_err();
        assert!(debug.contains(OTHER_COMMIT), "{debug}");
        assert!(debug.contains(HGRAPH_COMMIT), "{debug}");
    }
}
