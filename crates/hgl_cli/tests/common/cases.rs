//! Compare CLI and SDK result rows against the cases in fixture sources.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;

use hgl_driver::case_outcome::Status;
use hgl_driver::case_results::CaseResult;
use hgl_driver::source::parse_program_as_written;
use hgl_driver::tree::SourcePath;

/// Which cases the fixture command selected.
pub enum Suite {
    /// CLI rejection fixtures have one annotation per rejection.
    Rejections,
    /// SDK fixtures may also run integration tests.
    Native { integration: bool },
}

/// TST-12 to TST-15, TST-17: account for each selected case exactly once, by
/// its kind, its place and the name that the source gives it there.
/// `only` names the selected files, or is empty for the entire root.
pub fn check_results(root: &Path, report: &Path, suite: Suite, only: &[&Path]) -> Vec<CaseResult> {
    // UNIT-1: don't let the CLI's directory walk determine what we expect.
    let files: Vec<_> = walkdir::WalkDir::new(root)
        .sort_by_file_name()
        .into_iter()
        .map(|entry| entry.unwrap())
        .filter(|e| e.file_type().is_file() && e.path().extension().is_some_and(|ext| ext == "hgl"))
        .map(|entry| SourcePath::given(entry.into_path()))
        .collect();
    let parsed = parse_program_as_written(&files, Default::default(), true).unwrap();
    let integration = matches!(suite, Suite::Native { integration: true });
    let cases: Vec<CaseResult> = serde_json::from_slice(&fs::read(report).unwrap()).unwrap();
    let mut expected: HashMap<_, _> = hgl_runner::inventory(
        &parsed.sources,
        &parsed.files,
        &parsed.diagnostics,
        integration,
    )
    .into_iter()
    .map(|(kind, site)| ((kind, site.place.clone()), site))
    .collect();
    if !only.is_empty() {
        let selected: HashSet<_> = only.iter().map(|path| path.to_string_lossy()).collect();
        expected.retain(|(_, place), _| selected.contains(place.file.as_str()));
        for file in selected {
            assert!(
                expected.keys().any(|(_, place)| place.file == file),
                "no cases in {file}"
            );
        }
    }
    if matches!(suite, Suite::Rejections) {
        expected.retain(|(kind, _), _| *kind == hgl_runner::CaseKind::Rejection);
        // Count these five fixtures independently of the runner's owner
        // selection, including any case it wrongly marks as integration.
        let annotations = parsed
            .sources
            .files()
            .iter()
            .flat_map(|file| file.text().lines())
            .filter(|line| line.trim_start().starts_with("# expect-error("))
            .count();
        assert_eq!(cases.len(), annotations, "rejections in {}", root.display());
    }
    assert!(!expected.is_empty(), "no cases in {}", root.display());
    for case in &cases {
        let site = &case.site;
        assert_eq!(case.outcome, Status::Passed, "{site:?}: {:?}", case.reason);
        let written = expected.remove(&(case.kind, site.place.clone()));
        assert_eq!(
            written.as_ref(),
            Some(site),
            "unexpected, renamed or duplicate case"
        );
    }
    assert!(expected.is_empty(), "missing cases: {expected:?}");
    cases
}
