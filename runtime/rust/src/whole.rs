//! A fixed child with whole inputs. Branch and capture hosts supply
//! their own storage and decide what to retain after each completed walk.

use crate::flow::Job;
use crate::graph::{self, Walked};
use crate::hints::{Hint, Hints};
use crate::memory::{Frame, Link, Lower};
use crate::outer::{MOST_SPLITS, Parent, Source, Tell, Up};
use crate::publications::{Publications, Report};
use crate::views::News;
use crate::wakes::Found;
use crate::{Cx, Failure, In, InstanceId, Phase, Plan, Stored, Time};

/// A fresh graph is on walk zero even if its parent has already walked
/// at this time. Its stops must see the same walk as its runs (END-4).
fn child_walk(up: &Up<'_>, cx: &Cx<'_>) -> u64 {
    if up.started == cx.now() { 0 } else { cx.walk }
}

/// Branch and capture ports are whole inputs. A split further up still follows its
/// link through this frame to the map that owns it.
pub(crate) fn up<'a>(
    host: Lower<'a>,
    cx: &'a Cx<'_>,
    started: Time,
    walk: u64,
    stops: bool,
    unseen: &'a [Option<Source>],
) -> Up<'a> {
    let later = started == cx.now() && walk != cx.walk;
    Up {
        host,
        parent: Some(Parent {
            report: cx.report(),
            unseen,
        }),
        splits: &[None; MOST_SPLITS],
        slots: &[],
        valid: 0,
        arrived: 0,
        started: if later { -started } else { started },
        stops,
    }
}

/// The enclosing frames alone, for [`Reach`](crate::beyond::Reach) to read an outside
/// dictionary.
pub(crate) fn around(host: Lower<'_>) -> Up<'_> {
    Up {
        host,
        parent: None,
        splits: &[None; MOST_SPLITS],
        slots: &[],
        valid: 0,
        arrived: 0,
        started: crate::NEVER,
        stops: false,
    }
}

/// A hint belongs to one live child.
pub(crate) fn find(plan: &Plan, region: &mut Frame, at: Time, hint: Hint) -> Found {
    let mut found = Found::Nothing;
    plan.records
        .call(hint.node, Job::Find(region.write(), at, &mut found));
    found
}

/// Stop in the same input context as the child's final walk (END-4).
pub(crate) fn end(
    plan: &Plan,
    region: &mut Frame,
    host: Lower<'_>,
    cx: &Cx<'_>,
    started_walk: u64,
    unseen: &[Option<Source>],
) -> Result<(), Failure> {
    let up = up(
        host,
        cx,
        region.read().started(),
        started_walk,
        true,
        unseen,
    );
    graph::end(
        plan,
        &mut region.write().inside(&up),
        cx.now(),
        child_walk(&up, cx),
        u32::MAX,
        cx.shared(),
    )
}

/// What a child's outputs hold as a walk of it is complete, for its host to copy. It is
/// `pub` only because `BranchResult` names it.
pub struct Gave<'a> {
    lower: Lower<'a>,
    report: Option<Report<'a>>,
    pub(crate) now: Time,
    /// Whether the child entered on this walk.
    pub(crate) first: bool,
}

impl Gave<'_> {
    /// The same, for a host that says itself whether all of the result is to be copied.
    pub(crate) fn entering(&self, first: bool) -> Gave<'_> {
        Gave { first, ..*self }
    }

    /// The output at `link`, and what happened to it on this walk.
    pub(crate) fn of<T: Stored>(&self, link: Link<T>) -> (In<'_, T>, News) {
        let input = self.lower.input(link, self.now);
        let news = self
            .report
            .map_or_else(|| input.news(), |r| self.lower.publication(link, r));
        (input, news)
    }
}

/// Borrow the live state for one visit, leaving its lifetime to the host.
pub(crate) struct Whole<'a> {
    pub(crate) region: &'a mut Frame,
    pub(crate) hints: &'a mut Hints,
    pub(crate) publications: &'a mut Option<Box<Publications>>,
    pub(crate) unseen: &'a mut [Option<Source>],
    pub(crate) started_walk: u64,
    pub(crate) walking: &'a mut bool,
}

impl Whole<'_> {
    /// Gather once across waits. An entering child samples held arguments
    /// (CTRL-2). Later walks at the same time use publication reports (TIME-3).
    pub(crate) fn walk<'p>(
        self,
        plan: &Plan,
        host: Lower<'_>,
        cx: &Cx<'_>,
        ports: impl Iterator<Item = (Source, &'p Tell)>,
        retain: impl FnOnce(&Gave<'_>),
    ) -> Result<Walked, Box<Failure>> {
        let Self {
            region,
            hints,
            publications,
            unseen,
            started_walk,
            walking,
        } = self;
        let now = cx.now();
        let mut up = up(host, cx, region.read().started(), started_walk, false, &[]);
        let first = up.started == now;
        if !*walking {
            while let Some(hint) = hints.take_due(now, |at, hint| find(plan, region, at, hint)) {
                plan.levels.add(region.write().due(), hint.node);
            }
        }
        let mut child = Cx::new(now, InstanceId(0), hints, true).of(plan, cx.shared());
        child.walk = child_walk(&up, cx);
        if child.walk != 0 {
            let all = publications.get_or_insert_with(Box::default);
            if !*walking {
                all.clear();
            }
            child.publications = Some(all);
        }
        if !*walking {
            let mut frame = region.write().inside(&up);
            for (port, (source, tell)) in ports.enumerate() {
                let (news, valid, named) = tell(&frame.read(), now, child.report());
                if first {
                    unseen[port] = (!valid).then_some(source);
                } else if valid || news == News::Value {
                    // A passive input may have returned without waking us.
                    // A reported loss proves it held a value (END-5, TIME-3).
                    unseen[port] = None;
                }
                plan.ports[port].wake(news, named, |readers| {
                    for &reader in readers {
                        plan.levels.add(frame.due(), reader);
                    }
                });
            }
        }
        up.parent = Some(Parent {
            report: cx.report(),
            unseen,
        });
        let mut frame = region.write().inside(&up);
        let walked = graph::walk(plan, &mut frame, &mut child);
        *walking = matches!(walked, Ok(Walked::Waits));
        // A panic or a failed hook leaves every `capture`, and nobody reads the result.
        if let Err(failure) = &walked
            && failure.phase == Phase::Run
            && failure.code != Failure::PANIC
        {
            graph::settle(plan, &mut frame, &mut child);
        }
        // ERR-8. Completed writes also stand on the failing walk.
        if !*walking {
            retain(&Gave {
                lower: frame.read(),
                report: child.report(),
                now,
                first,
            });
        }
        walked
    }
}
