//! The JSON report shared by the CLI, target drivers and core gate (TST-15).

use std::fs::File;
use std::path::Path;
use std::process::ExitCode;

use hgl_runner::{CaseKind, CaseSite};
use serde::{Deserialize, Serialize};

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
    let written = File::create_new(path)
        .and_then(|file| serde_json::to_writer(file, &cases).map_err(std::io::Error::other));
    if let Err(error) = written {
        eprintln!("hgl: cannot write results to {}: {error}", path.display());
        return ExitCode::from(crate::EXIT_FAILED);
    }
    shown
}
