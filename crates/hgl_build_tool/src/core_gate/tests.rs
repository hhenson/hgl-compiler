//! Keep the core gate's case accounting and the suite root selection stable.

use super::*;
use Status::{Failed, NotRun, Passed};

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
    for name in ["conformance::pending", "conformance.runtime"] {
        let old: KnownGaps = toml::from_str(&format!("eval = [\"{name}\"]"))?;
        assert!(listed_cases(&old).is_err(), "{name}");
    }
    Ok(())
}

#[test]
fn pending_lists_reject_duplicates_and_tables_the_target_cannot_use() -> Result<()> {
    let name = "conformance.runtime::pending";
    let valid = format!("eval = [\"{name}\"]\n");
    for target in [CoreTarget::Hgraph, CoreTarget::HglRust] {
        assert_eq!(
            parse_pending_cases(target, &valid)?,
            BTreeSet::from([name.to_owned()])
        );
        assert!(parse_pending_cases(target, &format!("{valid}call = [\"{name}\"]")).is_err());
        assert!(parse_pending_cases(target, &format!("eval = [\"{name}\", \"{name}\"]")).is_err());
    }
    for table in ["rejections", "differences"] {
        let listed = format!("[{table}]\nknown = [\"{name}\"]");
        assert!(parse_pending_cases(CoreTarget::Hgraph, &listed)?.is_empty());
        assert!(parse_pending_cases(CoreTarget::Hgraph, &format!("{valid}{listed}")).is_err());
        assert!(parse_pending_cases(CoreTarget::HglRust, &listed).is_err());
        assert!(parse_pending_cases(CoreTarget::HglRust, &format!("[{table}]")).is_err());
    }
    Ok(())
}

// Use the same nested source and passing rows for each gate check.
fn rows(root: &Path, folder: &str) -> Result<[CaseResult; 2]> {
    fs::create_dir_all(root.join(folder))?;
    let file = root.join(folder).join("bell.hgl");
    fs::write(
        &file,
        "module conformance.runtime\n# expect-error(name, \"name.duplicate\")\nconst fn bad() -> i64 => 0\ntest ok { assert true }\nintegration_test live { assert true }\n",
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
        outcome: Passed,
        reason: None,
        cause: None,
    };
    Ok([
        row(CaseKind::Executable, "ok", 4, 6),
        row(CaseKind::Rejection, "bad", 3, 1),
    ])
}

/// TST-12 to TST-15, TST-17: the parser accounts for a case even if the
/// runner never lists it. A second result at another case's place cannot hide it.
#[test]
fn every_selected_owner_and_test_has_its_own_outcome() -> Result<()> {
    let root = tempfile::tempdir()?;
    let dir = root.path();
    let mut cases = rows(dir, "programs")?;
    let check = |cases: &[CaseResult], status| {
        verify(
            &SUITES[2],
            dir,
            cases,
            status,
            &Gaps::new(),
            &mut BTreeMap::new(),
            false,
        )
    };
    assert!(check(&cases, Some(0))?.is_empty());
    for status in [Some(1), None] {
        let problems = check(&cases, status)?;
        assert!(
            problems.iter().any(|p| p.contains("exit status")),
            "{status:?}"
        );
    }
    let file = &cases[1].site.place.file;
    assert_eq!(
        check(&cases[..1], Some(0))?,
        [format!("missing Rejection case at {file}:3:1")]
    );
    assert!(!check(&cases[1..], Some(0))?.is_empty());
    cases[1].site = cases[0].site.clone();
    cases[1].kind = CaseKind::Executable;
    assert!(
        check(&cases, Some(0))?
            .iter()
            .any(|p| p.contains("duplicate executable"))
    );
    Ok(())
}

/// TST-13, TST-15: only the listed cause excuses a failure, including
/// the nested path and bare const fn name of a rejection.
#[test]
fn gaps_require_the_exact_failure_and_must_still_occur() -> Result<()> {
    let root = tempfile::tempdir()?;
    // #2847: a Unix directory can itself contain a line-number separator.
    let dir = &root
        .path()
        .join(if cfg!(unix) { "build:1 core" } else { "core" });
    let runtime = &SUITES[2];
    let passing = rows(dir, "programs")?;
    for (table, index, cause, outcome, code) in [
        ("rejections.x", 1, Cause::Missing, Failed, 1),
        ("differences.x", 0, Cause::Difference, Failed, 1),
        ("eval", 0, Cause::Unsupported("eval".into()), NotRun, 2),
    ] {
        let key = [
            "conformance.runtime::ok",
            "conformance.runtime::programs/bell.hgl::bad",
        ][index];
        let mut cases = rows(dir, "programs")?;
        let known = toml::from_str(&format!("{table} = [\"{key}\"]"))?;
        let gaps = listed_cases(&known)?;
        let check = |suite, cases: &[CaseResult], exit, gaps: &Gaps| {
            verify(
                suite,
                dir,
                cases,
                Some(exit),
                gaps,
                &mut BTreeMap::new(),
                false,
            )
        };
        cases[index].outcome = outcome;
        let absent = check(runtime, &cases, code, &gaps)?;
        assert!(absent.iter().any(|p| p.contains("unexpected")));
        if outcome == NotRun {
            cases[index].cause = Some(Cause::Unsupported("other".into()));
            assert!(!check(runtime, &cases, code, &gaps)?.is_empty());
        }
        cases[index].cause = Some(cause);
        assert!(!check(runtime, &cases, code, &Gaps::new())?.is_empty());

        if let Some(wrong_table) = match table {
            "rejections.x" => Some("differences.x"),
            "differences.x" => Some("rejections.x"),
            _ => None,
        } {
            let wrong = toml::from_str(&format!("{wrong_table} = [\"{key}\"]"))?;
            let problems = check(runtime, &cases, code, &listed_cases(&wrong)?)?;
            assert!(
                problems
                    .iter()
                    .any(|p| p.contains("unexpected") && p.contains(key))
            );
        }

        // A language root claiming a runtime case cannot use its gap or
        // hide a pass or omission when the runtime root is checked next.
        if cases[index].kind == CaseKind::Executable {
            let wrong = check(&SUITES[1], &cases, code, &gaps)?;
            assert!(
                wrong
                    .iter()
                    .any(|p| p.contains("unexpected") && p.contains(key))
            );
        }
        let stale = format!("listed case passed or is missing: {key}");
        assert_eq!(check(runtime, &passing, 0, &gaps)?, [stale.as_str()]);
        assert!(check(runtime, &[], 0, &gaps)?.contains(&stale));

        let mut found = BTreeMap::new();
        let problems = verify(runtime, dir, &cases, Some(code), &gaps, &mut found, false)?;
        assert!(problems.is_empty(), "{problems:?}");
        // Regeneration may replace unsupported entries only. Rejection
        // failures and trace differences still need their reviewed cause.
        let regenerated = verify(
            runtime,
            dir,
            &cases,
            Some(code),
            &Gaps::new(),
            &mut found,
            true,
        )?;
        assert_eq!(regenerated.is_empty(), outcome == NotRun);
        if outcome == NotRun {
            assert_eq!(found[key], "eval");
        }
    }
    Ok(())
}

/// TST-14, TST-17: a lost integration marker must not select real-time cases.
#[test]
fn realtime_cases_are_excluded_by_module_and_path() -> Result<()> {
    for folder in ["programs", "realtime"] {
        let root = tempfile::tempdir()?;
        let mut cases = rows(root.path(), folder)?;
        // #2847: a declaration can have a one-word label.
        cases[1].site.name = "instantiate".into();
        if folder == "programs" {
            for row in &mut cases {
                row.site.module.push_str(".realtime");
            }
        }
        let problems = verify(
            &SUITES[2],
            root.path(),
            &cases,
            Some(0),
            &Gaps::new(),
            &mut BTreeMap::new(),
            false,
        )?;
        assert!(
            problems
                .iter()
                .any(|p| p.contains("real-time") && p.ends_with("::instantiate"))
        );
        assert_eq!(
            problems.iter().filter(|p| p.contains("real-time")).count(),
            2
        );
    }
    Ok(())
}

/// UNIT-1: a source behind a link is one of the suite, as it is for the
/// runner. A link to nothing is none.
#[cfg(unix)]
#[test]
fn linked_sources_are_in_the_inventory() -> Result<()> {
    use std::os::unix::fs::symlink;

    let root = tempfile::tempdir()?;
    let (suite, apart) = (root.path().join("suite"), root.path().join("apart"));
    fs::create_dir(&suite)?;
    let mut cases = rows(&apart, "programs")?;
    symlink(apart.join("programs"), suite.join("linked"))?;
    symlink(root.path().join("gone"), suite.join(".#lock.hgl"))?;
    assert_eq!(inventory_problems(&suite, &[])?.len(), 2);
    for case in &mut cases {
        case.site.place.file = suite.join("linked/bell.hgl").display().to_string();
    }
    assert!(inventory_problems(&suite, &cases)?.is_empty());
    assert!(inventory_problems(&root.path().join("gone"), &cases).is_err());
    // A link to a directory above it ends the walk.
    symlink(&suite, suite.join("loop"))?;
    let error = inventory_problems(&suite, &cases).unwrap_err();
    assert!(error.to_string().contains("loop"), "{error}");
    Ok(())
}

/// SDOC-9, TST-13: a rejected declaration takes its member's example with it.
#[test]
fn member_examples_survive_only_outside_rejected_items_in_their_file() -> Result<()> {
    let root = tempfile::tempdir()?;
    let member = "    /** Value.\n\n    Examples:\n        ~~~hgl\n        assert true\n        ~~~\n    */\n    value: i64";
    let item = format!(
        "module demo\n# expect-error(name, \"name.duplicate\")\nstruct Bad {{\n{member}\n}}\n"
    );
    fs::write(
        root.path().join("members.hgl"),
        format!("{item}struct Good {{\n{member}\n}}\n"),
    )?;
    // Keep identical offsets in a different file without the annotation.
    fs::write(
        root.path().join("other.hgl"),
        item.replace("expect-error", "description:"),
    )?;
    let parsed = parse_program_as_written(
        &[SourcePath::given(root.path().into())],
        Default::default(),
        true,
    )
    .unwrap();
    let cases = hgl_runner::inventory(&parsed.sources, &parsed.files, &parsed.diagnostics, false);
    let at = |file: &str, line| {
        cases
            .iter()
            .any(|(_, site)| site.place.file.ends_with(file) && site.place.line == line)
    };
    assert_eq!(cases.len(), 3, "{cases:?}");
    assert!(at("members.hgl", 3) && at("members.hgl", 17) && at("other.hgl", 7));
    Ok(())
}

/// TST-14, TST-15, SDOC-9: a result counts for the case at its place only under
/// the name that the source gives it: of a test, a rejection and an example.
#[test]
fn a_result_under_another_name_is_no_result() -> Result<()> {
    let root = tempfile::tempdir()?;
    let mut cases = Vec::from(rows(root.path(), "programs")?);
    let example = "/** Value.\n\nExamples:\n    ~~~hgl\n    assert true\n    ~~~\n*/";
    let file = root.path().join("documented.hgl");
    fs::write(
        &file,
        format!("module conformance.runtime.more\n{example}\nconst fn one() -> i64 => 1\n"),
    )?;
    let parsed =
        parse_program_as_written(&[SourcePath::given(file)], Default::default(), true).unwrap();
    let found = hgl_runner::inventory(&parsed.sources, &parsed.files, &parsed.diagnostics, false);
    let [(kind, site)] = found.as_slice() else {
        panic!("{found:?}");
    };
    // As `hgl test` names it.
    assert_eq!(
        (site.module.as_str(), site.name.as_str(), site.place.line),
        ("conformance.runtime.more", "one#example-1", 5)
    );
    cases.push(CaseResult {
        site: site.clone(),
        kind: *kind,
        outcome: Passed,
        reason: None,
        cause: None,
    });
    let problems = inventory_problems(root.path(), &cases)?;
    assert!(problems.is_empty(), "{problems:?}");
    for index in 0..cases.len() {
        let name = std::mem::replace(&mut cases[index].site.name, "earlier".into());
        let problems = inventory_problems(root.path(), &cases)?;
        assert_eq!(problems.len(), 1, "{problems:?}");
        assert!(
            problems[0].contains(&format!("::{name}, and its result is of")),
            "{problems:?}"
        );
        cases[index].site.name = name;
    }
    Ok(())
}

/// TST-15: a runner that stops without results supplies no evidence.
#[cfg(unix)]
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: process")]
#[test]
fn absent_reports_fail_the_gate_after_every_suite_has_run() -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let root = tempfile::tempdir()?;
    let runner = root.path().join("runner");
    crate::executable::publish_executable(
        &runner,
        "#!/bin/sh\necho \"$2\" >> \"$0.log\"\nexit 23\n".as_bytes(),
        fs::Permissions::from_mode(0o700),
    );
    assert!(!check(
        &runner,
        root.path(),
        CoreTarget::Hgraph,
        false,
        None,
        None
    )?);
    let runs = fs::read_to_string(root.path().join("runner.log"))?;
    assert_eq!(runs.lines().count(), SUITES.len());
    // #4009: one retry starts just its own suite root.
    fs::remove_file(root.path().join("runner.log"))?;
    assert!(!check(
        &runner,
        root.path(),
        CoreTarget::Hgraph,
        false,
        None,
        Some("conformance.runtime")
    )?);
    let runs = fs::read_to_string(root.path().join("runner.log"))?;
    assert_eq!(runs.lines().count(), 1);
    assert!(runs.trim().ends_with("tests/conformance/runtime"));
    Ok(())
}

/// TST-14, TST-15: valid JSON and exit zero cannot hide a missing pass
/// during regeneration. A complete run may remove a stale unsupported row.
#[cfg(unix)]
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: process")]
#[test]
fn regeneration_requires_complete_reports() -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let root = tempfile::tempdir()?;
    let dir = root.path();
    let runner = dir.join("runner");
    crate::executable::publish_executable(
        &runner,
        "#!/bin/sh\ncp \"$2/results.json\" \"$6\"\n".as_bytes(),
        fs::Permissions::from_mode(0o700),
    );
    let path = dir.join("unsupported_cases.toml");
    let original = "# Header\n\nold = [\"conformance.runtime::ok\"]\n";
    fs::write(&path, original)?;
    let check = || check_with_list(&runner, dir, CoreTarget::Hgraph, true, None, None, &path);
    for suite in &SUITES {
        let directory = dir.join("tests").join(suite.module.replace('.', "/"));
        let cases = rows(&directory, "programs")?;
        fs::write(directory.join("results.json"), serde_json::to_vec(&cases)?)?;
    }
    let runtime = dir.join("tests/conformance/runtime");
    let file = runtime.join("programs/bell.hgl");
    let mut text = fs::read_to_string(&file)?;
    text.push_str("test second { assert true }\n");
    fs::write(&file, text)?;
    assert!(!check()?);
    assert_eq!(fs::read_to_string(&path)?, original);
    let json = runtime.join("results.json");
    let mut cases: Vec<CaseResult> = serde_json::from_slice(&fs::read(&json)?)?;
    let mut second = cases[0].site.clone();
    second.name = "second".into();
    second.place.line = 6;
    cases.push(CaseResult {
        site: second,
        kind: CaseKind::Executable,
        outcome: Passed,
        reason: None,
        cause: None,
    });
    fs::write(json, serde_json::to_vec(&cases)?)?;
    assert!(check()?);
    assert!(!fs::read_to_string(path)?.contains("runtime::ok"));
    Ok(())
}
