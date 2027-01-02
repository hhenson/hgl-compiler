//! Share the packed step's native jobs across Core roots and exact SDK cases.
//! The tester still sees one result per original retry group.

use super::{Job, Result, Selection, Step, first_failure};
use std::cmp::Reverse;
use std::fs;
use std::io;
use std::path::Path;
use std::sync::{Condvar, Mutex};

struct Work {
    group: usize,
    name: Option<String>,
}

impl Work {
    // Source bytes estimate the relative cost of multi-file programs. Cases
    // without a fixture directory retain their order after the large groups.
    fn size(&self, root: &Path, job: Job) -> u64 {
        let directory = match job {
            Job::Core(Some(module)) => root
                .join("spec/hgl_core/tests")
                .join(module.replace('.', "/")),
            Job::Docs => root.join("spec/hgl_core/hgl"),
            _ => {
                let Some(folder) = self
                    .name
                    .as_deref()
                    .and_then(|n| n.strip_prefix("fixtures::"))
                else {
                    return 0;
                };
                let fixtures = root.join("crates/hgl_cli/tests/hgraph/fixtures");
                match folder.strip_prefix("full_") {
                    Some(name) => fixtures.join("full").join(name),
                    None => fixtures.join(folder),
                }
            }
        };
        walkdir::WalkDir::new(directory)
            .into_iter()
            .flatten()
            .filter(|entry| entry.path().extension().is_some_and(|e| e == "hgl"))
            .filter_map(|entry| entry.metadata().ok())
            .map(|file| file.len())
            .sum()
    }
}

fn prioritize(list: &mut [Work], root: &Path, plan: &[Job]) {
    list.sort_by_cached_key(|work| Reverse(work.size(root, plan[work.group])));
    // The largest item comes off the end in constant time.
    list.reverse();
}

#[derive(Default)]
struct Group {
    remaining: usize,
    code: u8,
}

#[derive(Default)]
struct Queue {
    ready: Vec<Work>,
    rest: Vec<Work>,
    serial: Vec<Work>,
    groups: Vec<Group>,
    free: usize,
    error: Option<String>,
}

impl Queue {
    fn take(&mut self, jobs: usize) -> Option<(Work, usize)> {
        // The last worker to return its grant runs the real-time tier alone.
        if self.ready.is_empty() && self.free == jobs {
            let work = self.serial.pop()?;
            self.free = 0;
            return Some((work, jobs));
        }
        if self.free == 0 || self.ready.is_empty() {
            return None;
        }
        // Divide again at every launch. Earlier (larger) programs take the
        // remainder, and a short queue can give a build several jobs.
        let grant = self.free.div_ceil(self.ready.len());
        self.free -= grant;
        Some((self.ready.pop().unwrap(), grant))
    }

    fn finish(
        &mut self,
        step: &Step<'_>,
        index: usize,
        grant: usize,
        job: Job,
        code: u8,
    ) -> Result<()> {
        self.free += grant;
        let group = &mut self.groups[index];
        group.code = first_failure(group.code, code);
        group.remaining -= 1;
        if group.remaining == 0 {
            step.report
                .result(io::stdout().lock(), &job.id(), group.code == 0)?;
            if matches!(job, Job::Harness("--gate-runtime")) {
                // Preserve the runtime barrier without waiting for Core.
                self.ready.splice(..0, self.rest.drain(..));
            }
        }
        Ok(())
    }
}

/// List with the serial launcher's validation, then run one exact filter
/// per name. Core and documentation keep their own source inventory checks.
pub(super) fn run(step: &Step<'_>, plan: &[Job], jobs: usize) -> Result<u8> {
    let mut queue = Queue {
        free: jobs,
        ..Queue::default()
    };
    let mut seen = std::collections::HashSet::new();
    let mut wait_for_runtime = false;
    for (group, &job) in plan.iter().enumerate() {
        let list = if matches!(job, Job::Harness(_)) {
            let file = tempfile::NamedTempFile::new()?;
            let code = step.run(job, 1, Selection::Inventory(file.path()))?;
            if code != 0 {
                // A failed list is a completed, retryable program. A stop or
                // supervision error instead propagates through step.run above.
                step.report.result(io::stdout().lock(), &job.id(), false)?;
                queue.groups.push(Group { remaining: 0, code });
                continue;
            }
            let names = fs::read_to_string(file.path())?;
            let mut list = Vec::new();
            for name in names.lines() {
                if name.is_empty() || !seen.insert(name.to_owned()) {
                    return Err(format!("empty or repeated SDK test name: {name:?}").into());
                }
                list.push(Work {
                    group,
                    name: Some(name.to_owned()),
                });
            }
            if list.is_empty() {
                return Err(format!("empty inventory for {}", job.id()).into());
            }
            list
        } else {
            vec![Work { group, name: None }]
        };
        queue.groups.push(Group {
            remaining: list.len(),
            code: 0,
        });
        match job {
            Job::Harness("--full") => {
                let integration = fs::read_to_string(
                    step.root
                        .join("crates/hgl_cli/tests/hgraph/integration.txt"),
                )?;
                if integration.trim().is_empty() {
                    return Err("empty SDK integration list".into());
                }
                // Partition the actual ignored inventory, retaining a single
                // sdk:full result across both phases, including sanitizers.
                let names: std::collections::HashSet<_> = integration.lines().collect();
                for work in list {
                    if work
                        .name
                        .as_deref()
                        .is_some_and(|name| names.contains(name))
                    {
                        queue.serial.push(work);
                    } else {
                        queue.ready.push(work);
                    }
                }
                queue.serial.reverse();
            }
            Job::Harness("--gate-runtime") => {
                wait_for_runtime = true;
                queue.ready.extend(list);
            }
            Job::Harness("--gate-rest") if wait_for_runtime => queue.rest = list,
            _ => queue.ready.extend(list),
        }
    }
    for list in [&mut queue.ready, &mut queue.rest] {
        prioritize(list, step.root, plan);
    }
    let workers = jobs.min(queue.ready.len() + queue.rest.len()).max(1);
    let state = Mutex::new(queue);
    let changed = Condvar::new();
    let worker = || {
        let mut queue = state.lock().unwrap();
        while queue.error.is_none() {
            let Some((work, grant)) = queue.take(jobs) else {
                if queue.ready.is_empty() && queue.rest.is_empty() {
                    break;
                }
                queue = changed.wait(queue).unwrap();
                continue;
            };
            drop(queue);
            let job = plan[work.group];
            let selection = work
                .name
                .as_deref()
                .map_or(Selection::Root, Selection::Case);
            let result = step.run(job, grant, selection);
            queue = state.lock().unwrap();
            if let Err(error) =
                result.and_then(|code| queue.finish(step, work.group, grant, job, code))
            {
                queue.error.get_or_insert_with(|| error.to_string());
            }
            changed.notify_all();
        }
    };
    // Scoped threads borrow the step and join before its caches can go away,
    // including on cancellation or a failed spawn.
    std::thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(worker);
        }
    });
    let queue = state.into_inner().unwrap();
    if let Some(error) = queue.error {
        return Err(error.into());
    }
    if queue.free != jobs || queue.groups.iter().any(|group| group.remaining != 0) {
        return Err("incomplete packed SDK run".into());
    }
    Ok(queue
        .groups
        .into_iter()
        .map(|group| group.code)
        .fold(0, first_failure))
}

/// #5145: a long queue can use all twelve slots. If several completions
/// arrive together, the largest remaining build gets the spare job.
#[test]
fn grants_follow_available_jobs_and_source_size() -> Result<()> {
    let tree = tempfile::tempdir()?;
    let large = tree
        .path()
        .join("crates/hgl_cli/tests/hgraph/fixtures/full/large");
    fs::create_dir_all(&large)?;
    fs::write(large.join("example.hgl"), "module example")?;
    let mut queue = Queue {
        free: 12,
        ready: (0..14)
            .map(|i| Work {
                group: 0,
                name: Some(format!("case{i}")),
            })
            .collect(),
        ..Queue::default()
    };
    for _ in 0..12 {
        assert_eq!(queue.take(12).unwrap().1, 1);
    }
    assert!(queue.take(12).is_none());
    queue.free += 3;
    queue.ready[0].name = Some("fixtures::full_large".into());
    prioritize(&mut queue.ready, tree.path(), &[Job::Harness("--full")]);
    let (first, grant) = queue.take(12).unwrap();
    assert_eq!(first.name.as_deref(), Some("fixtures::full_large"));
    assert_eq!(grant, 2);
    assert_eq!(queue.take(12).unwrap().1, 1);
    assert_eq!(queue.free, 0);
    Ok(())
}

/// #5145: neither real-time case may start with another grant outstanding.
#[test]
fn real_time_cases_take_the_pool_one_at_a_time() {
    let mut queue = Queue {
        free: 3,
        serial: ["second", "first"]
            .map(|name| Work {
                group: 0,
                name: Some(name.into()),
            })
            .into(),
        ..Queue::default()
    };
    assert!(queue.take(4).is_none());
    queue.free += 1;
    for expected in ["first", "second"] {
        let (case, grant) = queue.take(4).unwrap();
        assert_eq!(case.name.as_deref(), Some(expected));
        assert_eq!(grant, 4);
        assert!(queue.take(4).is_none());
        queue.free += grant;
    }
    assert!(queue.take(4).is_none());
}

/// #5145: even a failed runtime list releases the rest of the gate.
/// The standalone command preserves the first script's exit status.
#[cfg(unix)]
#[test]
fn standalone_inventory_failure_preserves_status_and_releases_rest() -> Result<()> {
    use std::os::unix::fs::PermissionsExt;

    let tree = tempfile::tempdir()?;
    crate::executable::publish_executable(
        &tree.path().join("scripts/check-hgraph-sdk.sh"),
        r#"#!/bin/sh
set -eu
if [ "$3" = --gate-runtime ]; then exit 42; fi
if [ "$4" = --inventory ]; then echo example > "$5"; exit 0; fi
echo "$5" > ran
"#
        .as_bytes(),
        fs::Permissions::from_mode(0o700),
    );
    let step = Step {
        root: tree.path(),
        standalone: Some(Path::new("harness")),
        report: &super::programs::Report::default(),
        files: &super::GateFiles {
            timings: tempfile::tempdir()?,
            store: None,
            survey: None,
            earlier: None,
        },
    };
    let plan = super::sdk_plan(super::Suite::GateSdk, true, true);
    assert_eq!(run(&step, &plan, 4)?, 42);
    assert_eq!(fs::read_to_string(tree.path().join("ran"))?, "example\n");
    Ok(())
}
