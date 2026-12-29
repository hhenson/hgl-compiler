//! Find live release artifacts verified by the same attempt of a main push.

use std::collections::{BTreeMap, BTreeSet};
use std::process::Command;

use serde::Deserialize;
use serde_json::Value;

use crate::{Result, text};

const REQUIRED: [&str; 5] = [
    "verify",
    "verify-debug",
    "hosted-check",
    "verify-linux",
    "verify-debug-linux",
];

#[derive(Deserialize)]
struct WorkflowRun {
    id: u64,
    head_sha: String,
    head_branch: String,
    event: String,
    status: String,
    conclusion: Option<String>,
    run_attempt: u64,
}

struct VerifiedRun {
    id: u64,
    macos: u64,
    linux: u64,
    build_commit: String,
}

impl VerifiedRun {
    fn outputs(&self, tag_commit: &str) -> String {
        format!(
            "run-id={}\nartifact-id={}\nlinux-artifact-id={}\ntag-commit={tag_commit}\nbuild-commit={}",
            self.id, self.macos, self.linux, self.build_commit
        )
    }
}

#[derive(Deserialize)]
struct Job {
    name: String,
    conclusion: Option<String>,
}

#[derive(Deserialize)]
struct Artifact {
    id: u64,
    name: String,
    expired: bool,
}

fn github_items(endpoint: &str, key: &str, fields: &[(&str, &str)]) -> Result<Vec<Value>> {
    let mut command = Command::new("gh");
    command.args([
        "api",
        "--method",
        "GET",
        "--jq",
        &format!(".{key}[] | @json"),
        endpoint,
    ]);
    // Only the newest page of successful pushes can trigger tree lookups.
    // Keep paging through exact matches, jobs and artifacts.
    if !fields.contains(&("status", "success")) {
        command.arg("--paginate");
    }
    for (key, value) in fields {
        command.args(["--raw-field", &format!("{key}={value}")]);
    }
    Ok(text(&mut command)?
        .lines()
        .map(serde_json::from_str)
        .collect::<serde_json::Result<_>>()?)
}

fn github_tree(repository: &str, commit: &str) -> Result<Option<String>> {
    let response = text(
        Command::new("gh").args(["api", &format!("repos/{repository}/git/commits/{commit}")]),
    )?;
    Ok(root_tree(&serde_json::from_str(&response)?, commit))
}

fn root_tree(object: &Value, commit: &str) -> Option<String> {
    // The root tree includes every submodule's gitlink, even below subdirectories.
    object["tree"]["sha"]
        .as_str()
        .filter(|sha| {
            object["sha"] == commit && sha.len() == 40 && sha.bytes().all(|b| b.is_ascii_hexdigit())
        })
        .map(str::to_owned)
}

// A missing tree rules out this comparison, not the release.
fn available_tree(result: Result<Option<String>>, commit: &str) -> Option<String> {
    match result {
        Ok(Some(tree)) => Some(tree),
        Ok(None) => {
            eprintln!("Cannot compare release trees: no valid tree for {commit}");
            None
        }
        Err(error) => {
            eprintln!("Cannot compare release trees: lookup for {commit} failed: {error}");
            None
        }
    }
}

fn verified_run(
    repository: &str,
    commit: &str,
    current_run: &str,
    mut items: impl FnMut(&str, &str, &[(&str, &str)]) -> Result<Vec<Value>>,
    mut tree: impl FnMut(&str, &str) -> Result<Option<String>>,
) -> Result<Option<VerifiedRun>> {
    let base = format!("repos/{repository}/actions");
    let mut tag_tree = None;
    // Preserve exact-commit reuse while an independent workspace test is running.
    for filter in [("head_sha", commit), ("status", "success")] {
        let runs = items(
            &format!("{base}/workflows/release.yml/runs"),
            "workflow_runs",
            &[
                ("branch", "main"),
                ("event", "push"),
                filter,
                ("per_page", "100"),
            ],
        )?;
        for run in runs {
            let run: WorkflowRun = serde_json::from_value(run)?;
            if !matches!(run.status.as_str(), "in_progress" | "completed")
                || run.head_branch != "main"
                || run.event != "push"
                || run.id.to_string() == current_run
            {
                continue;
            }
            if run.head_sha != commit {
                if filter.0 == "head_sha"
                    || run.status != "completed"
                    || run.conclusion.as_deref() != Some("success")
                {
                    continue;
                }
                if tag_tree.is_none() {
                    tag_tree = available_tree(tree(repository, commit), commit);
                    if tag_tree.is_none() {
                        return Ok(None);
                    }
                }
                if available_tree(tree(repository, &run.head_sha), &run.head_sha) != tag_tree {
                    continue;
                }
            }
            let WorkflowRun {
                id, run_attempt, ..
            } = run;
            let jobs = items(
                &format!("{base}/runs/{id}/attempts/{run_attempt}/jobs"),
                "jobs",
                &[("per_page", "100")],
            )?;
            let mut passed = BTreeSet::new();
            for job in jobs {
                let job: Job = serde_json::from_value(job)?;
                if job.conclusion.as_deref() == Some("success") {
                    passed.insert(job.name);
                }
            }
            if !REQUIRED.iter().all(|job| passed.contains(*job)) {
                continue;
            }
            let artifacts = items(
                &format!("{base}/runs/{id}/artifacts"),
                "artifacts",
                &[("per_page", "100")],
            )?;
            let mut live = BTreeMap::new();
            for artifact in artifacts {
                let artifact: Artifact = serde_json::from_value(artifact)?;
                if !artifact.expired {
                    live.insert(artifact.name, artifact.id);
                }
            }
            if let (Some(macos), Some(linux)) = (
                live.get(&format!("hgl-macos-arm64-{run_attempt}")),
                live.get(&format!("hgl-linux-x86_64-{run_attempt}")),
            ) {
                return Ok(Some(VerifiedRun {
                    id,
                    macos: *macos,
                    linux: *linux,
                    build_commit: run.head_sha,
                }));
            }
        }
    }
    Ok(None)
}

/// Print the reuse workflow outputs if both verified bundles are still live.
pub(crate) fn find_verified_run(repository: &str, commit: &str, current_run: &str) -> Result<()> {
    if let Some(run) = verified_run(repository, commit, current_run, github_items, github_tree)? {
        println!("{}", run.outputs(commit));
    }
    Ok(())
}

#[cfg(test)]
mod tests;
