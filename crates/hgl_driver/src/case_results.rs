//! The JSON report shared by the CLI, target drivers and core gate (TST-15).

use std::path::Path;
use std::process::ExitCode;

use hgl_runner::{CaseKind, CaseSite};
use serde::{Deserialize, Serialize};
use tempfile::NamedTempFile;

use crate::case_outcome::{CaseOutcome, Status};

/// One row of `hgl test --results-json`, in the order printed.
#[derive(Serialize, Deserialize)]
pub struct CaseResult {
    /// Identity and position in the source.
    #[serde(flatten)]
    pub site: CaseSite,
    /// Executable or rejection (TST-15).
    pub kind: CaseKind,
    /// Whether it passed, failed or could not run.
    pub outcome: Status,
    /// The full explanation, absent on success.
    pub reason: Option<String>,
    /// A specific cause where known, independent of the rendered message.
    pub cause: Option<Cause>,
}

/// Conditions the core gate can distinguish from other failures.
#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Cause {
    /// TST-13: only missing errors.
    Missing,
    /// A source-located trace difference.
    Difference,
    /// A source-located refusal by the target, with the form it cannot write.
    Unsupported(String),
}

/// Writes the same rows the command just printed. Never truncate another
/// output of the run (including a record or native results file).
pub(crate) fn write_results<'a>(
    path: Option<&Path>,
    sites: impl Iterator<Item = &'a CaseSite>,
    outcomes: &[(&str, CaseKind, CaseOutcome)],
    shown: ExitCode,
) -> ExitCode {
    let Some(path) = path else { return shown };
    let cases: Vec<_> = sites
        .zip(outcomes)
        .map(|(site, (_, kind, result))| CaseResult {
            site: site.clone(),
            kind: *kind,
            outcome: result.status(),
            reason: result.reason().map(str::to_owned),
            cause: match result {
                CaseOutcome::Missing(_) => Some(Cause::Missing),
                CaseOutcome::Difference(_) => Some(Cause::Difference),
                CaseOutcome::Unsupported { form, .. } => Some(Cause::Unsupported(form.clone())),
                _ => None,
            },
        })
        .collect();
    // TST-15: publish only complete JSON, even if the command is interrupted.
    let directory = path
        .parent()
        .filter(|dir| !dir.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let written = NamedTempFile::new_in(directory).and_then(|mut file| {
        serde_json::to_writer(&mut file, &cases).map_err(std::io::Error::other)?;
        file.persist_noclobber(path).map_err(|error| error.error)
    });
    if let Err(error) = written {
        eprintln!("hgl: cannot write results to {}: {error}", path.display());
        return ExitCode::from(crate::EXIT_FAILED);
    }
    shown
}

/// TST-15: publish a complete report once, preserving an existing destination.
#[test]
fn results_never_replace_an_earlier_report() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("cases.json");
    let site = CaseSite::default();
    let write = |outcome, status| {
        write_results(
            Some(&path),
            std::iter::once(&site),
            &[("t", CaseKind::Executable, outcome)],
            status,
        )
    };
    assert_eq!(
        write(CaseOutcome::Passed, ExitCode::SUCCESS),
        ExitCode::SUCCESS
    );
    assert_eq!(
        write(CaseOutcome::Failed("failed".into()), ExitCode::FAILURE),
        ExitCode::from(crate::EXIT_FAILED)
    );
    let rows: Vec<CaseResult> = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].outcome, Status::Passed);
    assert_eq!(std::fs::read_dir(directory.path()).unwrap().count(), 1);
}
