//! Nodes that tell the test what happens to them. A test and the instances it
//! runs are on one thread, and so is what they share.

use std::cell::RefCell;
use std::sync::Arc;

use crate::common::Alone;
use hgl_engine::{Cx, Fault, In, NodeDesc, NodeId, Out, Parts, Piece, Place, Plan, Time, stored};

/// What a [`Play`] does when it is evaluated.
#[derive(Clone, Copy)]
pub enum Act {
    Write(i64),
    Lose,
    /// Writes, then takes the value back.
    TakeBack,
}

thread_local! {
    static LOG: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    static FAILS: RefCell<Vec<&'static str>> = const { RefCell::new(Vec::new()) };
    static PANICS: RefCell<Vec<&'static str>> = const { RefCell::new(Vec::new()) };
    static ACTS: RefCell<Vec<(i64, Act)>> = const { RefCell::new(Vec::new()) };
}

/// What the nodes said since the last call.
pub fn log() -> Vec<String> {
    LOG.take()
}

/// From now on these steps fail, each named as in the log: `run 2`.
pub fn fail(steps: &[&'static str]) {
    FAILS.set(steps.to_vec());
}

/// What the sources do from now on, each by its number.
pub fn play(acts: &[(i64, Act)]) {
    ACTS.set(acts.to_vec());
}

/// The code of a step that was told to fail. The line is the node's number.
pub const TOLD: &str = "test.told_to_fail";

/// From now on these steps panic.
pub fn panic_in(steps: &[&'static str]) {
    PANICS.set(steps.to_vec());
}

/// Says that a node takes a step, and fails or panics if it was told to.
/// `more` is not a part of the step's name.
pub fn say(step: &str, id: i64, more: &str) -> Result<(), Fault> {
    let step = format!("{step} {id}");
    let failed = FAILS.with_borrow(|fails| fails.contains(&&*step));
    LOG.with_borrow_mut(|log| log.push(format!("{step}{more}")));
    let panics = PANICS.with_borrow(|panics| panics.contains(&&*step));
    assert!(!panics, "told to panic in {step}");
    let at = Place {
        file: "nodes.hgl",
        line: id as u32,
    };
    if failed {
        Err(Fault::new(TOLD, at))
    } else {
        Ok(())
    }
}

/// What a view shows: its value, whether it was published now, or lost.
fn shown(view: In<'_, i64>) -> String {
    let value = view.value().map_or("-".to_owned(), i64::to_string);
    let what = match (view.modified(), view.lost()) {
        (true, _) => " new",
        (_, true) => " lost",
        _ => "",
    };
    format!(" {value}{what}")
}

/// The type of a constant of `Piece`.
macro_rules! type_of {
    (PASSIVE) => {
        u64
    };
    (SINK) => {
        bool
    };
}

/// Writes a node with a number that says each of its steps.
macro_rules! talking {
    ($name:ident, $in:ty, $out:ty, $($constant:ident = $value:expr,)* |$id:ident, $inputs:pat_param, $result:pat_param| $run:block) => {
        stored! { pub struct $name {} }
        impl Piece for $name {
            const DESC: &'static NodeDesc = &NodeDesc {
                name: stringify!($name),
                at: Place { file: "nodes.hgl", line: 1 },
            };
            const STARTS: bool = true;
            const STOPS: bool = true;
            $(const $constant: type_of!($constant) = $value;)*
            type Consts = i64;
            type In = $in;
            type Out = $out;

            fn init(id: &i64) -> Result<Self, Fault> {
                say("init", *id, "")?;
                Ok($name {})
            }
            fn start(&mut self, id: &i64, cx: &mut Cx<'_>) -> Result<(), Fault> {
                say("start", *id, &format!(" at {}", cx.now()))
            }
            fn run(&mut self, $id: &i64, $inputs: <$in as hgl_engine::Inputs>::Views<'_>, $result: &mut Out<'_, $out>, _: &mut Cx<'_>) -> Result<(), Fault> {
                $run
            }
            fn stop(&mut self, id: &i64, _: <$in as hgl_engine::Inputs>::Views<'_>, out: In<'_, $out>, cx: &mut Cx<'_>) -> Result<(), Fault> {
                let out = out.last_modified().map_or("never".to_owned(), |at| at.to_string());
                say("stop", *id, &format!(" at {}, out {out}", cx.now()))
            }
        }
    };
}
// A source. It does what `play` told it to.
talking!(Play, (), i64, |id, (), out| {
    say("run", *id, "")?;
    let acts = ACTS.take();
    match acts.iter().find(|(of, _)| of == id) {
        Some((_, Act::Write(value))) => out.write(*value),
        Some((_, Act::Lose)) => out.invalidate(),
        Some((_, Act::TakeBack)) => {
            out.write(-1);
            out.invalidate();
        }
        None => {}
    }
    ACTS.set(acts);
    Ok(())
});

// Gives its input on, also its loss.
talking!(Pass, (i64,), i64, |id, (value,), out| {
    say("run", *id, &shown(value))?;
    match value.value() {
        Some(value) => out.write(*value),
        None => out.invalidate(),
    }
    Ok(())
});

// Adds two inputs.
talking!(Join, (i64, i64), i64, |id, (left, right), out| {
    say("run", *id, &(shown(left) + &shown(right)))?;
    if let (Some(left), Some(right)) = (left.value(), right.value()) {
        out.write(left + right);
    }
    Ok(())
});

// As `Join`, with its second input passive.
talking!(
    Aside,
    (i64, i64),
    i64,
    PASSIVE = 0b10,
    |id, (left, right), out| {
        say("run", *id, &(shown(left) + &shown(right)))?;
        if let (Some(left), Some(right)) = (left.value(), right.value()) {
            out.write(left + right);
        }
        Ok(())
    }
);

// A list of two connections, passive as one input, between two others.
talking!(
    Mixed,
    (i64, Parts<i64, 2>, i64),
    i64,
    PASSIVE = 0b010,
    |id, (first, [a, b], last), out| {
        say("run", *id, &[first, a, b, last].map(shown).concat())?;
        out.write(0);
        Ok(())
    }
);

// Keeps what it reads in the graph, and is woken by nothing (FN-3).
talking!(
    NullSink,
    (i64,),
    (),
    PASSIVE = 0b1,
    SINK = true,
    |id, _, _| { say("run", *id, "") }
);

stored! {
    /// A sink that says nothing.
    pub struct Quiet {}
}
impl Piece for Quiet {
    const DESC: &'static NodeDesc = &NodeDesc {
        name: "Quiet",
        at: Place {
            file: "nodes.hgl",
            line: 1,
        },
    };
    const SINK: bool = true;
    type Consts = ();
    type In = (i64,);
    type Out = ();

    fn init((): &()) -> Result<Self, Fault> {
        Ok(Quiet {})
    }
    fn run(
        &mut self,
        (): &(),
        _: (In<'_, i64>,),
        _: &mut Out<'_, ()>,
        _: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        Ok(())
    }
}

/// An instance, and what each walk of it says.
pub struct Run(pub Alone);

impl Run {
    /// Starts an instance at 5 and forgets what it said.
    pub fn start(plan: Plan) -> Self {
        let run = Run(Alone::start(&Arc::new(plan), 5).expect("no node fails"));
        log();
        run
    }

    /// Wakes these nodes and walks at `now`, with the sources doing `acts`.
    /// Gives what the nodes said, without those sources.
    pub fn walk(&mut self, now: Time, woken: &[NodeId], acts: &[(i64, Act)]) -> Vec<String> {
        play(acts);
        for node in woken {
            self.0.wake(*node);
        }
        self.0.cycle(now).expect("no node fails");
        play(&[]);
        let played = |line: &String| acts.iter().any(|(id, _)| *line == format!("run {id}"));
        let mut said = log();
        said.retain(|line| !played(line));
        said
    }

    /// The result: its value, and when it was last published.
    pub fn result(&self) -> Option<(i64, Time)> {
        let result = self.0.result::<i64>().expect("the graph has a result");
        Some((*result.value()?, result.last_modified()?))
    }
}
