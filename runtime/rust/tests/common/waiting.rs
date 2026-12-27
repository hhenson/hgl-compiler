//! Nodes that wait again and again, for the counts and the bench.

use hgl_engine::{
    Alarm, Cx, Dict, Fault, In, Join, NodeDesc, Out, Piece, Scheduler, Time, Timer, Wire, Wiring,
    stored,
};

use super::members::MAP;
use super::waits::desc;

/// How a [`Waiter`] asks for its next wake.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wait {
    /// Not at all.
    Unused,
    Untagged,
    /// Under the same tag each time.
    Tag,
    /// Under another tag each time, of the same length.
    NewTag,
    /// Without a tag. Then it moves [`MOVES`] of the wakes that it holds.
    Moves,
}

/// See [`Wait::Moves`].
pub const MOVES: i64 = 100;

stored! {
    /// A [`Wait`], the time between two wakes, and how many more wakes it holds,
    /// each with a tag, which are not due in any run.
    pub struct Waiting { wait: i64, gap: Time, held: i64 }
}

impl Waiting {
    pub fn new(wait: Wait, gap: Time, held: i64) -> Self {
        let wait = wait as i64;
        Waiting { wait, gap, held }
    }
}

/// The time of what is held, so long after an evaluation.
const FAR: Time = 1 << 45;

/// A tag of eight letters. It is made without an allocation.
fn tag(room: &mut [u8; 8], mut number: i64) -> &str {
    for letter in room.iter_mut().rev() {
        *letter = b'a' + (number % 16) as u8;
        number /= 16;
    }
    str::from_utf8(room).expect("it has letters alone")
}

stored! {
    /// It starts to wait when its input ticks, for 1 us more than that says, and gives
    /// how often it was evaluated.
    pub struct Waiter { scheduler: Scheduler, count: i64 }
}
impl Piece for Waiter {
    const DESC: &'static NodeDesc = &desc("waiter", 60);
    type Consts = Waiting;
    type In = (i64,);
    type Out = i64;

    fn init(_: &Waiting) -> Result<Self, Fault> {
        let scheduler = Scheduler::new();
        Ok(Waiter {
            scheduler,
            count: 0,
        })
    }

    fn timer(&mut self) -> Option<Timer<'_>> {
        Some(Timer::Scheduler(&mut self.scheduler))
    }

    fn run(
        &mut self,
        waiting: &Waiting,
        (first,): (In<'_, i64>,),
        out: &mut Out<'_, i64>,
        cx: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        const UNUSED: i64 = Wait::Unused as i64;
        const TAG: i64 = Wait::Tag as i64;
        const NEW_TAG: i64 = Wait::NewTag as i64;
        const MOVE: i64 = Wait::Moves as i64;
        let Waiter { scheduler, count } = self;
        let (room, at) = (&mut [0; 8], Self::DESC.at);
        let mut wait = waiting.gap;
        if first.modified()
            && let Some(first) = first.value()
        {
            wait = 1 + first;
            for held in 0..waiting.held {
                scheduler.after(FAR + held, Some(tag(room, held)), false, cx, at)?;
            }
        }
        *count += 1;
        out.write(*count);
        match waiting.wait {
            UNUSED => {}
            TAG => scheduler.after(wait, Some("again"), false, cx, at)?,
            NEW_TAG => scheduler.after(wait, Some(tag(room, 1 << 28 | *count)), false, cx, at)?,
            _ => scheduler.after(wait, None, false, cx, at)?,
        }
        if waiting.wait == MOVE {
            for nth in 0..MOVES {
                // Far from one another in the order of their times, before and after.
                let moved = (*count * MOVES + nth) * 7919;
                let tag = tag(room, moved % waiting.held);
                scheduler.after(
                    FAR + moved * 31 % (4 * waiting.held),
                    Some(tag),
                    false,
                    cx,
                    at,
                )?;
            }
        }
        Ok(())
    }
}

stored! {
    /// The same with an alarm. It reads the time between two wakes alone.
    pub struct Alarmed { alarm: Alarm, count: i64 }
}
impl Piece for Alarmed {
    const DESC: &'static NodeDesc = &desc("alarmed", 61);
    type Consts = Waiting;
    type In = (i64,);
    type Out = i64;

    fn init(_: &Waiting) -> Result<Self, Fault> {
        let alarm = Alarm::new();
        Ok(Alarmed { alarm, count: 0 })
    }

    fn timer(&mut self) -> Option<Timer<'_>> {
        Some(Timer::Alarm(&mut self.alarm))
    }

    fn run(
        &mut self,
        waiting: &Waiting,
        (first,): (In<'_, i64>,),
        out: &mut Out<'_, i64>,
        cx: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        let ticked = first.value().filter(|_| first.modified());
        let wait = ticked.map_or(waiting.gap, |first| 1 + first);
        self.alarm.after(wait, cx, Self::DESC.at)?;
        self.count += 1;
        out.write(self.count);
        Ok(())
    }
}

/// `map(fn(first) => p(first), d)`, for a [`Waiter`] or an [`Alarmed`].
pub fn waiting<P>(
    wiring: &mut Wiring,
    d: Wire<Dict<i64, i64>>,
    how: Waiting,
) -> Wire<Dict<i64, i64>>
where
    P: Piece<Consts = Waiting, In = (i64,), Out = i64>,
{
    wiring.map(MAP, Join::Inner, (d,), |inner, (first,)| {
        inner.node::<P>(how, (first,))
    })
}
