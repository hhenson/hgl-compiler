//! Reuse requires live artifacts from the particular verified attempt.

use serde_json::json;

use super::*;

struct Responses {
    run: Value,
    newer: Option<Value>,
    unavailable: Option<&'static str>,
    trees: BTreeMap<&'static str, String>,
    jobs: Vec<Value>,
    artifacts: Vec<Value>,
}

impl Default for Responses {
    fn default() -> Self {
        Self {
            run: json!({ "id": 2, "head_sha": "same", "head_branch": "main", "event": "push",
                "status": "in_progress", "run_attempt": 3 }),
            newer: None,
            unavailable: None,
            trees: BTreeMap::new(),
            jobs: REQUIRED
                .into_iter()
                .map(|name| json!({ "name": name, "conclusion": "success" }))
                .collect(),
            artifacts: vec![
                json!({ "id": 10, "name": "hgl-macos-arm64-3", "expired": false }),
                json!({ "id": 11, "name": "hgl-linux-x86_64-3", "expired": false }),
            ],
        }
    }
}

impl Responses {
    fn verified_run(&self) -> Option<String> {
        verified_run(
            "test/project",
            "same",
            "1",
            |endpoint, key, fields| {
                assert_eq!(fields.last(), Some(&("per_page", "100")));
                let relative = endpoint
                    .strip_prefix("repos/test/project/actions/")
                    .unwrap();
                Ok(match (relative, key) {
                    ("workflows/release.yml/runs", "workflow_runs") => {
                        assert_eq!(fields[..2], [("branch", "main"), ("event", "push")]);
                        match fields[2] {
                            ("head_sha", "same") if self.run["head_sha"] != "same" => {
                                return Ok(vec![]);
                            }
                            ("head_sha", "same") | ("status", "success") => {}
                            _ => panic!("unexpected filter"),
                        }
                        let mut runs = Vec::new();
                        if let Some(newer) = &self.newer {
                            runs.push(newer.clone());
                        }
                        runs.push(self.run.clone());
                        runs
                    }
                    ("runs/2/attempts/3/jobs", "jobs") => self.jobs.clone(),
                    ("runs/2/artifacts", "artifacts") => self.artifacts.clone(),
                    _ => panic!("unexpected list: {endpoint}/{key}"),
                })
            },
            |repository, commit| {
                assert_eq!(repository, "test/project");
                assert_ne!(
                    self.run["head_sha"], "same",
                    "exact reuse needs no tree lookup"
                );
                if self.unavailable == Some(commit) {
                    return Err("commit unavailable".into());
                }
                Ok(self.trees.get(commit).cloned())
            },
        )
        .unwrap()
        .map(|run| run.outputs("same"))
    }
}

#[test]
fn workspace_test_does_not_gate_verification_reuse() {
    let mut fixture = Responses::default();
    for (status, outcome) in [
        ("in_progress", Value::Null),
        ("completed", json!("failure")),
        ("completed", json!("success")),
    ] {
        fixture.run["status"] = json!(status);
        fixture
            .jobs
            .push(json!({ "name": "hgraph-macos", "conclusion": outcome }));
        assert_eq!(
            fixture.verified_run().unwrap(),
            "run-id=2\nartifact-id=10\nlinux-artifact-id=11\ntag-commit=same\nbuild-commit=same"
        );
        fixture.jobs.pop();
    }
}

#[test]
fn the_tree_must_belong_to_the_requested_commit() {
    let sha = "a".repeat(40);
    let mut object = json!({ "sha": "merge", "tree": { "sha": sha } });
    assert_eq!(root_tree(&object, "merge"), Some(sha));
    assert_eq!(root_tree(&object, "other"), None);
    for invalid in [Value::Null, json!(""), json!("z".repeat(40))] {
        object["tree"]["sha"] = invalid;
        assert_eq!(root_tree(&object, "merge"), None);
    }
}

#[test]
fn a_successful_main_merge_can_supply_the_tag_bundles() {
    let mut fixture = Responses::default();
    fixture.run["head_sha"] = json!("merge");
    fixture.run["status"] = json!("completed");
    fixture.run["conclusion"] = json!("success");
    assert_eq!(fixture.verified_run(), None);
    fixture.trees.insert("same", "tree".into());
    assert_eq!(fixture.verified_run(), None);
    fixture.trees.insert("merge", "changed-submodule".into());
    assert_eq!(fixture.verified_run(), None);
    fixture.trees.insert("merge", "tree".into());
    assert_eq!(
        fixture.verified_run().unwrap(),
        "run-id=2\nartifact-id=10\nlinux-artifact-id=11\ntag-commit=same\nbuild-commit=merge"
    );

    fixture.run["conclusion"] = json!("failure");
    assert_eq!(fixture.verified_run(), None);
    fixture.run["conclusion"] = json!("success");
    fixture.run["status"] = json!("in_progress");
    assert_eq!(fixture.verified_run(), None);
    fixture.run["status"] = json!("completed");
    fixture.jobs[0]["conclusion"] = json!("failure");
    assert_eq!(fixture.verified_run(), None);
    fixture.jobs[0]["conclusion"] = json!("success");
    fixture.artifacts[0]["expired"] = json!(true);
    assert_eq!(fixture.verified_run(), None);
}

#[test]
fn a_failed_lookup_skips_the_candidate_or_falls_back_to_a_fresh_build() {
    let mut fixture = Responses::default();
    fixture.run["head_sha"] = json!("merge");
    fixture.run["status"] = json!("completed");
    fixture.run["conclusion"] = json!("success");
    fixture.trees.insert("same", "tree".into());
    fixture.trees.insert("merge", "tree".into());
    let mut newer = fixture.run.clone();
    newer["id"] = json!(3);
    newer["head_sha"] = json!("newer");
    fixture.newer = Some(newer);
    fixture.unavailable = Some("newer");
    assert!(fixture.verified_run().unwrap().starts_with("run-id=2\n"));

    fixture.unavailable = Some("same");
    assert_eq!(fixture.verified_run(), None);
}

#[test]
fn every_verifier_has_to_succeed() {
    let mut fixture = Responses::default();
    for index in 0..fixture.jobs.len() {
        for outcome in [Value::Null, json!("failure"), json!("skipped")] {
            fixture.jobs[index]["conclusion"] = outcome;
            assert_eq!(fixture.verified_run(), None);
        }
        fixture.jobs[index]["conclusion"] = json!("success");
    }
    fixture.jobs.pop();
    assert_eq!(fixture.verified_run(), None);
}

#[test]
fn verifiers_match_publish_dependencies() {
    let source = include_str!("../../../../../.github/workflows/release.yml");
    let line_feed = source.replace("\r\n", "\n");
    let carriage_return_line_feed = line_feed.replace('\n', "\r\n");
    for contents in [&line_feed, &carriage_return_line_feed] {
        let needs = contents
            .lines()
            .skip_while(|&line| line != "  publish:")
            .skip(1)
            .find_map(|line| line.strip_prefix("    needs: ["))
            .expect("publication job dependencies");
        let needed: BTreeSet<_> = needs
            .strip_suffix(']')
            .unwrap()
            .split(',')
            .map(str::trim)
            .filter(|job| !["reuse-build", "bundle", "bundle-linux"].contains(job))
            .collect();
        assert_eq!(needed, REQUIRED.into_iter().collect());
    }
}

/// The build tool embeds core's modules, so a job that builds it needs the
/// submodules. Without them 2026.12.17 failed after its tag was public.
#[test]
fn jobs_that_build_the_tool_check_out_the_submodules() {
    let source = include_str!("../../../../../.github/workflows/release.yml");
    let mut jobs: Vec<(&str, String)> = Vec::new();
    for line in source.lines().skip_while(|&line| line != "jobs:").skip(1) {
        match line
            .strip_prefix("  ")
            .and_then(|name| name.strip_suffix(':'))
        {
            Some(name) if !name.starts_with([' ', '#']) => jobs.push((name, String::new())),
            _ => {
                if let Some((_, text)) = jobs.last_mut() {
                    text.push_str(line);
                    text.push('\n');
                }
            }
        }
    }
    let builds = ["cargo ", "package-release.sh", "check-debug-release.sh"];
    let building: Vec<_> = jobs
        .iter()
        .filter(|(_, text)| builds.iter().any(|&command| text.contains(command)))
        .collect();
    assert!(building.len() >= 9, "found only {} jobs", building.len());
    for (name, text) in building {
        assert!(
            text.contains("          submodules: recursive\n"),
            "job {name} of release.yml builds the tool without the submodules"
        );
    }
}

#[test]
fn artifacts_must_be_live_from_the_verified_attempt() {
    let mut fixture = Responses::default();
    fixture.artifacts[1]["expired"] = json!(true);
    assert_eq!(fixture.verified_run(), None);
    fixture.artifacts[1]["expired"] = json!(false);
    fixture.artifacts[1]["name"] = json!("hgl-linux-x86_64-2");
    assert_eq!(fixture.verified_run(), None);
}

#[test]
fn the_run_must_match_source_and_exclude_the_current_run() {
    let mut fixture = Responses::default();
    for (field, wrong) in [
        ("head_sha", json!("different")),
        ("head_branch", json!("branch")),
        ("event", json!("workflow_dispatch")),
        ("id", json!(1)),
        ("status", json!("queued")),
    ] {
        let previous = std::mem::replace(&mut fixture.run[field], wrong);
        assert_eq!(fixture.verified_run(), None);
        fixture.run[field] = previous;
    }
}
