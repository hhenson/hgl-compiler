//! `logger`: the records that nodes write, and the wakes that were dropped (CAP-2,
//! CAP-4).
//!
//! The engine writes no text. A [`LogRecord`] says what happened, and the caller of the
//! run puts it where it likes: see [`Given::log`](crate::Given::log).

use crate::given::Given;
use crate::graph;
use crate::piece::{Cx, NodeDesc};
use crate::plan::Plan;
use crate::stored::registered;
use crate::views::Time;

/// `LogLevel`, in the order of core: its number is what `convert<i64>` gives.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    /// Below all others.
    Debug,
    /// What a log has by default.
    Info,
    /// Of a wake that was dropped, for example.
    Warning,
    /// Above all others.
    Error,
}

impl Level {
    /// The level at `place` in the order of core. Panics at any other place.
    pub fn of(place: usize) -> Self {
        [Level::Debug, Level::Info, Level::Warning, Level::Error][place]
    }
}

/// One record. It lives as long as the call that it is given to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LogRecord<'a> {
    /// Its level: not below that of the log.
    pub level: Level,
    /// The node that it is of.
    pub node: &'static NodeDesc,
    /// The evaluation time.
    pub time: Time,
    /// What it says.
    pub said: Said<'a>,
}

/// What a record says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Said<'a> {
    /// The message of a program.
    Text(&'a str),
    /// The first wake of a node that was dropped since it started: one that it asked
    /// for at this time, which had passed (CAP-4).
    Dropped(Time),
    /// How many more were dropped until it stopped.
    MoreDropped(u64),
}

/// `logger`, as a node has it: see [`Cx::logger`](crate::Cx::logger).
#[derive(Clone, Copy)]
pub struct Logger<'c> {
    given: &'c Given,
    /// The node, by its `seq` in the plan. Its name is looked up for a record that is
    /// kept, so that an evaluation without one pays nothing.
    plan: &'c Plan,
    node: u32,
    now: Time,
}

impl<'c> Logger<'c> {
    pub(crate) fn new(given: &'c Given, plan: &'c Plan, node: u32, now: Time) -> Self {
        Logger {
            given,
            plan,
            node,
            now,
        }
    }

    /// The level of the log. A record below it is dropped.
    pub fn level(self) -> Level {
        self.given.level
    }

    /// `log_message(logger, level, message)`
    pub fn message(self, level: Level, message: &str) {
        self.write(level, Said::Text(message));
    }

    fn write(self, level: Level, said: Said<'_>) {
        if level < self.given.level {
            return;
        }
        if let Some(log) = &self.given.log {
            log(&LogRecord {
                level,
                node: graph::node_of(self.plan, self.node),
                time: self.now,
                said,
            });
        }
    }
}

/// How many wakes of a node were dropped since it started. It lies in the node's timer,
/// so a node that starts again begins with none.
#[derive(Default)]
pub(crate) struct Drops(u64);

registered! {
    [] Drops { Self(count) }
}

impl Drops {
    /// One more, that was asked for at `time`. The log is told of the first.
    #[cold]
    pub(crate) fn add(&mut self, time: Time, cx: &Cx<'_>) {
        if self.0 == 0 {
            cx.logger().write(Level::Warning, Said::Dropped(time));
        }
        self.0 += 1;
    }

    /// Tells the log of the others, as the node stops.
    pub(crate) fn tell(&self, cx: &Cx<'_>) {
        if self.0 > 1 {
            let more = Said::MoreDropped(self.0 - 1);
            cx.logger().write(Level::Info, more);
        }
    }
}
