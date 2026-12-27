//! Keep the core gate's case accounting and the suite root selection stable.

use super::*;

#[test]
fn writes_only_hgraph_gaps_and_preserves_the_failing_tables() -> Result<()> {
    let scratch = tempfile::tempdir()?;
    let file = scratch.path().join("unsupported_cases.toml");
    let tables = "# Rejection header\n[rejections]\n\"missing\" = [\"conformance.runtime::x::name\"]\n\n# Difference header\n[differences]\n\"hgl_core#1\" = [\n    \"conformance.runtime::other\",\n]\n";
    let old =
        format!("# Header\n\n\"stale reason\" = [\"conformance.runtime::stale\"]\n\n{tables}");
    let gaps = BTreeMap::from([("conformance.runtime::pending".into(), "an \"eval\"".into())]);
    write_list(&file, &old, &gaps)?;
    assert_eq!(
        fs::read_to_string(&file)?,
        format!(
            "# Header\n\n\"an \\\"eval\\\"\" = [\n    \"conformance.runtime::pending\",\n]\n\n{tables}"
        ),
    );
    Ok(())
}

#[test]
fn listed_names_belong_to_a_suite_module() -> Result<()> {
    let known: KnownGaps = toml::from_str(
        "\"an eval\" = [\"conformance.runtime::pending\"]\n[rejections]\n\"missing\" = [\"conformance.language.rejected::programs/bell.hgl::cold\"]\n",
    )?;
    assert!(listed_cases(&known).is_ok());
    let old: KnownGaps = toml::from_str("\"an eval\" = [\"conformance::pending\"]\n")?;
    assert!(listed_cases(&old).is_err());
    Ok(())
}

/// TST-12 to TST-15, TST-17: the parser accounts for a case even if the
/// runner never lists it. A second result at another case's place cannot hide it.
#[test]
fn every_selected_owner_and_test_has_its_own_outcome() -> Result<()> {
    let root = tempfile::tempdir()?;
    let file = root.path().join("suite.hgl");
    fs::write(
        &file,
        "module conformance.runtime\n# expect-error(name, \"name.duplicate\")\nfn bad() {}\ntest ok { assert true }\nintegration_test live { assert true }\n",
    )?;
    let row = |kind, name: &str, line, column| CaseResult {
        site: hgl_runner::CaseSite {
            module: "conformance.runtime".into(),
            name: name.into(),
            place: Place {
                file: file.display().to_string(),
                line,
                column,
            },
        },
        kind,
        outcome: Status::Passed,
        reason: None,
        cause: None,
    };
    let test = || row(CaseKind::Executable, "ok", 4, 6);
    let rejection = || row(CaseKind::Rejection, "bad", 3, 1);
    let check = |cases: &[CaseResult]| {
        verify(
            &SUITES[2],
            root.path(),
            cases,
            Some(0),
            &mut Gaps::new(),
            &mut BTreeMap::new(),
        )
    };
    assert!(check(&[test(), rejection()])?.is_empty());
    assert_eq!(
        check(&[test()])?,
        [format!("missing Rejection case at {}:3:1", file.display())]
    );
    assert!(!check(&[test(), test()])?.is_empty());
    assert!(!check(&[rejection()])?.is_empty());
    Ok(())
}
