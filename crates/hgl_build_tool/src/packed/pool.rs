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
    groups: Vec<Group>,
    free: usize,
    error: Option<String>,
}

impl Queue {
    fn take(&mut self) -> Option<(Work, usize)> {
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
    for (group, &job) in plan.iter().enumerate() {
        let list = if matches!(job, Job::Harness(_)) {
            let file = tempfile::NamedTempFile::new()?;
            let code = step.run(job, 1, Selection::Inventory(file.path()))?;
            if code != 0 {
                return Err(format!("cannot list {} (exit {code})", job.id()).into());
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
        if matches!(job, Job::Harness("--gate-rest")) {
            queue.rest = list;
        } else {
            queue.ready.extend(list);
        }
    }
    for list in [&mut queue.ready, &mut queue.rest] {
        prioritize(list, step.root, plan);
    }
    let workers = jobs.min(queue.ready.len() + queue.rest.len());
    let state = Mutex::new(queue);
    let changed = Condvar::new();
    let worker = || {
        let mut queue = state.lock().unwrap();
        while queue.error.is_none() {
            let Some((work, grant)) = queue.take() else {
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
        assert_eq!(queue.take().unwrap().1, 1);
    }
    assert!(queue.take().is_none());
    queue.free += 3;
    queue.ready[0].name = Some("fixtures::full_large".into());
    prioritize(&mut queue.ready, tree.path(), &[Job::Harness("--full")]);
    let (first, grant) = queue.take().unwrap();
    assert_eq!(first.name.as_deref(), Some("fixtures::full_large"));
    assert_eq!(grant, 2);
    assert_eq!(queue.take().unwrap().1, 1);
    assert_eq!(queue.free, 0);
    Ok(())
}
