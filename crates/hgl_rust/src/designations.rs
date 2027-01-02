//! Where a graph gives a `ref` input a connection whose designation the engine does not keep
//! (TIME-10, FN-16, CTRL-13). Such a graph is refused.
//!
//! ```text
//! noticed(if on { bid } else { ask })     the selection leads to `bid` and then to `ask`. The
//!                                         engine copies the value, so `noticed` would be told
//!                                         of one connection that stays
//! noticed(capture(pick, a, b).value)      the same: `.value` is a copy beside the part, also
//!                                         where that copy goes on with `a` (ERR-8.5)
//! noticed(book[k].bid)                    a node of the engine copies the field of whichever
//!                                         entry `k` chooses, so a saved reference would move on
//!                                         with `k` (END-10)
//! map{keys: ks}(noticed, items)           a member whose key `items` has not has no reference
//!                                         (MAP-8), and the engine gives it one all the same
//! ```
//!
//! A connection crosses such a boundary where a branch, a member of a `map`, a step of a
//! `reduce` or a `capture` gives it, and where a node of the engine gives its value on. Into
//! one of these it goes with its reference, so nothing is asked of that way.
//!
//! [`Designations::of`] reads the lowered graphs alone. It goes through each of them, and
//! through the graphs that these call, until no answer grows. It takes all that a local is
//! given for what it holds, in whatever order, and a part for the whole. So it can refuse a
//! use that the engine has right, and passes none that it has not. Only a use by a node with
//! a `ref` input or a `ref` result is ever refused.
//!
//! An argument of a `capture` is asked of on the way in too. Where the part gives it to a
//! `ref` input, a new part starts by its designation and not by its value (ERR-8.3), and the
//! engine has no such start:
//!
//! ```text
//! fn passes(x: i64) -> bool => noticed(x)
//! capture(passes, offer(on, a))           refused, as `capture(noticed, offer(on, a))` is
//! ```

use std::collections::{BTreeMap, BTreeSet, HashMap};

use hgl_analyser::Type;
use hgl_diagnostics::Location;
use hgl_lower::Lowered;
use hgl_lower::each::{Each, Over};
use hgl_lower::selection::{Graph, Output, Step};
use hgl_lower::services::BodyId;
use hgl_lower::statement::{Inside, Statement};
use hgl_lower::types::fixed_list_size;
use hgl_lower::wire::{
    Call, FixedFold, FixedMap, FixedSource, Follow, Join, KeyedMap, MapSource, Membership, Operand,
    Parts, ReadKind, Selector, StructOp, Unwritten, Wired,
};

use crate::collections::Keyed;

/// Why the designation of a connection is lost.
///
/// A connection can have several reasons, and the last of them in this order is the one that
/// is reported. So a reason only ever moves down the list, and [`Designations::of`] ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Lost {
    /// CTRL-13. The value of a selection.
    Selected,
    /// What a `map` gives.
    Mapped,
    /// What a `reduce` gives, or a side of its step.
    Reduced,
    /// The value of a `capture`.
    Captured,
    /// A connection whose value a node of the engine gives on.
    Copied,
    /// END-10. An entry with parts that a live key chooses. Each part is a node that copies
    /// that part of whatever entry the key has.
    Chosen,
    /// MAP-8. An entry of a split argument, in a `map` that can have a member without it.
    Missing,
}

impl Lost {
    /// How many there are.
    const COUNT: usize = Self::Missing as usize + 1;

    /// What the connection is called in a refusal.
    fn what(self) -> &'static str {
        match self {
            Self::Selected => "a `ref` input that is given what an `if` or a `switch` gives",
            Self::Mapped => "a `ref` input that is given what a `map` makes of a reference",
            Self::Reduced => {
                "a `ref` input that is given what a `reduce` gives, or a side of its step"
            }
            Self::Captured => "a `ref` input that is given the value of a `capture`",
            Self::Copied => "a `ref` input that is given another form of a reference",
            Self::Chosen => "a `ref` input that is given a part of an entry that a key selects",
            Self::Missing => {
                "a `ref` input that is given an entry that a member of a `map` can lack"
            }
        }
    }
}

/// A `capture` whose result holds a reference behind a node that does not say what it leads to
/// as the part ends. The value would stay where it has to go on (ERR-8.5, #5501).
const KEPT: &str =
    "a `capture` of what a `map` or a `reduce` makes of a reference, or of another form of one";
/// A `capture` that gives an argument to a `ref` input, itself or through graph calls.
pub(crate) const REFERRED: &str = "a `capture` that gives a connection to a `ref` parameter";

/// A use that is refused: where it is, and what it is.
type Refused = (Location, &'static str);

/// What is known of a connection.
#[derive(Clone, Default, PartialEq)]
struct Carried {
    /// The parameters of the graph that it can be, or a part of which it can be.
    parameters: BTreeSet<usize>,
    /// Whether it can be the `ref` result of a node.
    made: bool,
    /// Whether it can be an entry of a dictionary, which leads elsewhere as the key changes.
    chosen: bool,
    /// Whether it can be an argument of the `capture` whose part this is in.
    argument: bool,
    /// The boundary behind which its designation is lost, if it crossed one.
    lost: Option<Lost>,
    /// Whether it crossed one that gives the value on, and not the endpoint that this was of,
    /// to a `capture` around it. An `if`, a `switch` and another `capture` give both.
    copied: bool,
}

impl Carried {
    fn join(&mut self, other: &Self) {
        self.parameters.extend(&other.parameters);
        self.made |= other.made;
        self.chosen |= other.chosen;
        self.argument |= other.argument;
        // `None` is less than any reason.
        self.lost = self.lost.max(other.lost);
        self.copied |= other.copied;
    }

    /// The same where its designation is lost for the reason `why`.
    fn without(mut self, why: Lost) -> Self {
        self.lost = self.lost.max(Some(why));
        self
    }

    /// The same behind `boundary`. A connection that is no reference has none to lose.
    fn behind(mut self, boundary: Lost) -> Self {
        if self.made || self.chosen || !self.parameters.is_empty() {
            self = self.without(boundary);
            self.copied |= boundary != Lost::Captured;
        }
        // What is given on is a connection of the boundary.
        self.argument = false;
        self
    }
}

/// What the callers of a graph need of it.
#[derive(Default)]
struct Summary {
    /// The parameters that a `ref` input can be given.
    named: BTreeSet<usize>,
    /// Those of them that a `ref` parameter is given, and not an ordinary input that the
    /// result of its node can name.
    referred: BTreeSet<usize>,
    /// Those that a `capture` can give as its value from behind such a node: see [`KEPT`].
    kept: BTreeSet<usize>,
    result: Carried,
    refused: Option<Refused>,
}

impl Summary {
    /// Whether this says anything that `had`, of the round before, did not. Of a refusal it
    /// counts that there is one, and not which use it is of: only the first does so grow.
    fn differs(&self, had: &Self) -> bool {
        self.named != had.named
            || self.referred != had.referred
            || self.kept != had.kept
            || self.result != had.result
            || self.refused.is_some() != had.refused.is_some()
    }

    /// How often the summary of a graph with so many inputs can grow: by each input in each
    /// of the four sets, by each mark and each reason of the result, and by a refusal.
    fn growths(inputs: usize) -> usize {
        const SETS: usize = 4;
        const MARKS: usize = 4;
        SETS * inputs + MARKS + Lost::COUNT + 1
    }
}

/// The first refused use in each graph that has one.
#[derive(Debug, Default)]
pub(crate) struct Designations(BTreeMap<BodyId, Refused>);

impl Designations {
    /// Looks through all graphs of the program.
    pub(crate) fn of(lowered: &Lowered) -> Self {
        // Without such a node no designation is ever asked for.
        let refers = lowered.nodes.iter().any(|node| {
            node.output.as_ref().is_some_and(|output| output.reference)
                || node.inputs.iter().any(|input| input.reference)
        });
        if !refers {
            return Self::default();
        }
        let mut summaries: HashMap<BodyId, Summary> = HashMap::new();
        // What is known only grows, so each round but the last adds to some summary.
        let graphs = lowered.graphs.bodies();
        let graphs = graphs.filter_map(|(_, graph)| graph.as_ref().ok());
        let inputs = graphs.map(|graph| graph.graph.captures.inputs.len());
        let most = inputs.map(Summary::growths).sum::<usize>() + 1;
        let mut rounds = 0;
        loop {
            assert!(
                rounds < most,
                "internal error: what references lead to is not settled after {most} rounds"
            );
            rounds += 1;
            let mut changed = false;
            for (id, graph) in lowered.graphs.bodies() {
                let Ok(graph) = graph else { continue };
                let found = summary(lowered, &summaries, &graph.graph);
                let had = summaries.entry(id).or_default();
                changed |= found.differs(had);
                *had = found;
            }
            if !changed {
                break;
            }
        }
        let refused = summaries.into_iter();
        Self(
            refused
                .filter_map(|(id, summary)| Some((id, summary.refused?)))
                .collect(),
        )
    }

    /// The first refused use in the graph `id`.
    pub(crate) fn refused(&self, id: BodyId) -> Option<Refused> {
        self.0.get(&id).copied()
    }
}

/// What is known of `graph`, with what is known of the others so far.
fn summary(lowered: &Lowered, known: &HashMap<BodyId, Summary>, graph: &Graph) -> Summary {
    let mut pass = Pass {
        lowered,
        known,
        found: Summary::default(),
    };
    let inputs = graph.captures.inputs.iter();
    let given = inputs.map(|&local| {
        let parameters = BTreeSet::from([local]);
        (
            local,
            Carried {
                parameters,
                ..Carried::default()
            },
        )
    });
    pass.found.result = pass.graph(&graph.body, given.collect());
    pass.found
}

/// The connections of one run of steps, by the number of each.
type Temps = HashMap<u32, Carried>;

/// The connections of a graph's locals, and what it returns.
#[derive(Clone, Default, PartialEq)]
struct Frame {
    locals: BTreeMap<usize, Carried>,
    returned: Carried,
}

/// The walk of one graph, and of the anonymous ones in it.
struct Pass<'a> {
    lowered: &'a Lowered<'a>,
    known: &'a HashMap<BodyId, Summary>,
    found: Summary,
}

impl Pass<'_> {
    /// What a graph returns whose locals hold `locals` at first. What is assigned later in a
    /// loop can be read before, so it is walked until the locals stay as they are.
    fn graph(&mut self, body: &[Statement], locals: BTreeMap<usize, Carried>) -> Carried {
        let mut frame = Frame {
            locals,
            ..Frame::default()
        };
        loop {
            let before = frame.clone();
            self.statements(body, &[], &mut frame);
            if frame == before {
                return frame.returned;
            }
        }
    }

    /// The connections of the last statement, of which what holds `body` takes its value.
    fn statements(&mut self, body: &[Statement], inputs: &[Carried], frame: &mut Frame) -> Temps {
        let mut temps = Temps::new();
        for statement in body {
            temps.clear();
            for step in &statement.steps {
                self.step(step, inputs, &mut temps, frame);
            }
        }
        temps
    }

    /// A `ref` input takes `given`.
    fn name(&mut self, given: &Carried, at: Location) {
        self.found.named.extend(&given.parameters);
        if let Some(lost) = given.lost {
            self.refuse((at, lost.what()));
        }
    }

    /// A `ref` parameter takes `given`.
    fn refer(&mut self, given: &Carried, at: Location) {
        self.found.referred.extend(&given.parameters);
        if given.argument {
            self.refuse((at, REFERRED));
        }
    }

    /// A `capture` gives `given` as its value, from behind a node that does not say what it
    /// leads to.
    fn keep(&mut self, given: &Carried, at: Location) {
        self.found.kept.extend(&given.parameters);
        if given.made {
            self.refuse((at, KEPT));
        }
    }

    fn refuse(&mut self, refused: Refused) {
        self.found.refused.get_or_insert(refused);
    }

    fn step(&mut self, step: &Step, inputs: &[Carried], temps: &mut Temps, frame: &mut Frame) {
        match step {
            Step::Wire(wire) => {
                let made = self.wired(&wire.what, wire.at, inputs, temps, frame);
                give(wire.gives.as_ref(), &made, temps, frame);
            }
            Step::KeyedMap(map) => {
                let given = member_inputs(map, inputs, temps, frame);
                let made = self.child(&map.child, &given).behind(Lost::Mapped);
                give(map.gives.as_ref(), &made, temps, frame);
            }
            Step::Reduction(fold) => {
                let mut items = taken(&fold.list.binding.from, inputs, temps, frame);
                if let Some(seed) = &fold.seed {
                    items.join(&taken(&seed.binding.from, inputs, temps, frame));
                }
                let captures = fold.captures.iter();
                let captures: Vec<_> = captures
                    .map(|binding| taken(&binding.from, inputs, temps, frame))
                    .collect();
                let made = self.folded(&fold.child, items, captures);
                give(Some(&fold.gives), &made, temps, frame);
            }
            Step::Selection(selection) => {
                let mut gives = vec![Carried::default(); selection.gives.len()];
                // CTRL-5. A branch can return, and then gives the result of the graph.
                let around = std::mem::take(&mut frame.returned);
                for branch in &selection.branches {
                    let last = self.statements(&branch.body.body, &[], frame);
                    for (made, source) in gives.iter_mut().zip(&branch.sources) {
                        made.join(&operand(source, &[], &last, frame));
                    }
                }
                let mut returns = selection.gives.iter();
                let returns = returns.any(|output| matches!(output, Output::Returned(_)));
                if returns || frame.returned != Carried::default() {
                    let returned = std::mem::take(&mut frame.returned);
                    frame.returned = returned.without(Lost::Selected);
                }
                frame.returned.join(&around);
                for (output, made) in selection.gives.iter().zip(gives) {
                    // CTRL-13. It leads to what the branch gives, also to an endpoint that is
                    // no reference.
                    give(Some(output), &made.without(Lost::Selected), temps, frame);
                }
            }
            Step::Each(each) => self.each(each, inputs, temps, frame),
            Step::Choice(choice) => {
                self.inside(&choice.on.inside, frame);
                for arm in &choice.arms {
                    let last = self.statements(&arm.body, &[], frame);
                    if let Some(from) = &arm.gives {
                        let made = operand(from, &[], &last, frame);
                        give(choice.gives.as_ref(), &made, temps, frame);
                    }
                }
            }
            Step::Block(block) => {
                let last = self.statements(&block.body, &[], frame);
                if let Some(from) = &block.from {
                    let made = operand(from, &[], &last, frame);
                    give(block.gives.as_ref(), &made, temps, frame);
                }
            }
            Step::Evaluate(evaluate) => self.inside(&evaluate.inside, frame),
            Step::Refused { .. } | Step::Reserve(_) | Step::Leave => {}
        }
    }

    /// The graphs in an ordinary value.
    fn inside(&mut self, inside: &[Inside], frame: &mut Frame) {
        for part in inside {
            self.statements(&part.body, &[], frame);
        }
    }

    /// CTRL-15. The passes of a loop, which are in the graph itself.
    fn each(&mut self, each: &Each, inputs: &[Carried], temps: &mut Temps, frame: &mut Frame) {
        match &each.over {
            Over::Positions { list, .. } | Over::Children { list, .. } => {
                let items = taken(list, inputs, temps, frame);
                for &name in &each.names {
                    frame.locals.entry(name).or_default().join(&items);
                }
            }
            Over::Range { lower, upper } => {
                self.inside(&lower.inside, frame);
                self.inside(&upper.inside, frame);
            }
            Over::Values(value) | Over::While(value) => self.inside(&value.inside, frame),
        }
        let last = self.statements(&each.pass, &[], frame);
        if let Some(entry) = &each.entry {
            let made = operand(&entry.from, &[], &last, frame);
            give(Some(&entry.gives), &made, temps, frame);
        }
    }

    /// The result of the graph of a member, a step or a captured part.
    fn child(&mut self, child: &Graph, given: &[Carried]) -> Carried {
        let mut frame = Frame::default();
        self.statements(&child.body, given, &mut frame);
        frame.returned
    }

    /// RED-2. What a `reduce` gives that combines `items`, its seed among them, by `child`.
    fn folded(&mut self, child: &Graph, items: Carried, captures: Vec<Carried>) -> Carried {
        // The sides of a step are other members as these come and go.
        let mut items = items.without(Lost::Reduced);
        items.copied = true;
        let mut given = vec![items.clone(), items.clone()];
        given.extend(captures);
        let mut made = self.child(child, &given);
        made.join(&items);
        made
    }

    /// RED-9. The same of core's own fold over a list of a fixed size, which `call` is of.
    fn fixed_fold(
        &mut self,
        (fold, call): (&FixedFold, &Call),
        inputs: &[Carried],
        temps: &Temps,
        frame: &Frame,
    ) -> Carried {
        let mut items = argument(call, fold.items, inputs, temps, frame);
        if let Some(zero) = fold.zero {
            items.join(&argument(call, zero, inputs, temps, frame));
        }
        let captures = fold.captures.iter();
        let captures = captures.map(|binding| taken(&binding.from, inputs, temps, frame));
        let captures = captures.collect();
        self.folded(&fold.child, items, captures)
    }

    /// MAP-7. What core's own map over lists of a fixed size gives, which `call` is of. Its
    /// positions are wired in the graph around, so this is no boundary.
    fn fixed_map(
        &mut self,
        (map, call): (&FixedMap, &Call),
        inputs: &[Carried],
        temps: &Temps,
        frame: &Frame,
    ) -> Carried {
        let given = map.inputs.iter().map(|input| match &input.source {
            FixedSource::Key => Carried::default(),
            FixedSource::Split(from) | FixedSource::Whole(from) | FixedSource::Configured(from) => {
                argument(call, *from, inputs, temps, frame)
            }
            FixedSource::Captured(binding) => taken(&binding.from, inputs, temps, frame),
        });
        let given: Vec<_> = given.collect();
        self.child(&map.child, &given)
    }

    fn wired(
        &mut self,
        what: &Wired,
        at: Location,
        inputs: &[Carried],
        temps: &Temps,
        frame: &Frame,
    ) -> Carried {
        match what {
            Wired::Call { call, .. } => {
                let given = call.inputs.iter();
                let given: Vec<_> = given
                    .map(|input| taken(&input.from, inputs, temps, frame))
                    .collect();
                // The writer wires the child of such a call, and does not call core's body.
                if let Some(map) = &call.positions {
                    return self.fixed_map((map, call), inputs, temps, frame);
                }
                let fold = call.fold.as_deref();
                let mut made = fold.map_or_else(Carried::default, |fold| {
                    self.fixed_fold((fold, call), inputs, temps, frame)
                });
                // Core's body is called where the writer has no form of the fold.
                made.join(&self.call(call, &given, at));
                made
            }
            Wired::Capture { capture, .. } => {
                let given = capture.inputs.iter();
                let given: Vec<_> = given
                    .map(|input| Carried {
                        argument: true,
                        ..taken(&input.from, inputs, temps, frame)
                    })
                    .collect();
                let made = self.child(&capture.child, &given);
                if made.copied {
                    self.keep(&made, at);
                }
                made.behind(Lost::Captured)
            }
            Wired::Captured { error: true, .. } => Carried::default(),
            Wired::Captured { capture: of, .. } => operand(of, inputs, temps, frame),
            Wired::Alias { of, .. } => taken(of, inputs, temps, frame),
            // TYPE-10, TYPE-14. Another type, which a node of the engine gives.
            Wired::View { of, .. } | Wired::Unsized { of, .. } => {
                taken(of, inputs, temps, frame).behind(Lost::Copied)
            }
            Wired::Struct { of, operation, .. } => match operation {
                StructOp::Proved => taken(of, inputs, temps, frame),
                StructOp::Cast | StructOp::LiftedCast => {
                    taken(of, inputs, temps, frame).behind(Lost::Copied)
                }
                StructOp::LiftedTest | StructOp::Test | StructOp::Presence(_) => Carried::default(),
            },
            // ERR-12. Any other read gives a value of its own.
            Wired::Read { of, reads, .. } => match reads.as_slice() {
                [read] if matches!(read.kind, ReadKind::Present) => {
                    taken(of, inputs, temps, frame).behind(Lost::Copied)
                }
                _ => Carried::default(),
            },
            Wired::Child { parent, of, by, .. } => {
                let of = taken(of, inputs, temps, frame);
                match &**by {
                    Selector::Member { .. } | Selector::At { .. } | Selector::Payload { .. } => of,
                    // EXPR-7, TIME-10. The dictionary can be any, also one of a node here.
                    Selector::Followed {
                        by: Follow::Key(_), ..
                    } => {
                        let entry = Carried { chosen: true, ..of };
                        // END-10. The engine names an entry that is a scalar. What has parts
                        // it copies, part by part (`Wiring::select_parts`).
                        if matches!(
                            Keyed::of(self.lowered.program, parent),
                            Some(Keyed::Dict(..))
                        ) {
                            entry
                        } else {
                            entry.without(Lost::Chosen)
                        }
                    }
                    Selector::Followed { .. } | Selector::Entry { .. } => of.behind(Lost::Copied),
                }
            }
            Wired::Made { ty, parts, .. } => {
                let mut made = Carried::default();
                let mut part = |from: &Result<Operand, Unwritten>| {
                    made.join(&taken(from, inputs, temps, frame));
                };
                match &**parts {
                    Parts::Entries(entries) => entries.iter().for_each(&mut part),
                    Parts::Members(members) => {
                        members.iter().for_each(|member| part(&member.from));
                    }
                    Parts::Keyed(entries) => entries.iter().for_each(|(_, entry)| part(entry)),
                    Parts::Compound { part: from, .. } => part(from),
                    Parts::Replaced { place, part: from } => {
                        part(from);
                        if let Ok(place) = place {
                            made.join(&operand(&place.root, inputs, temps, frame));
                        }
                    }
                }
                // TYPE-5. The connection of any other type is one that a node gives.
                match ty {
                    Type::Named { .. } | Type::Tuple(_) => made,
                    Type::List { size, .. } if fixed_list_size(size.as_ref()).is_some() => made,
                    _ => made.behind(Lost::Copied),
                }
            }
            Wired::Lifted { .. }
            | Wired::Ask { .. }
            | Wired::Constant { .. }
            | Wired::Silent { .. } => Carried::default(),
        }
    }

    /// The result of a call that is given `given`, in the order of the parameters.
    fn call(&mut self, call: &Call, given: &[Carried], at: Location) -> Carried {
        if let Some(anonymous) = call.anonymous() {
            let Ok(anonymous) = anonymous else {
                return Carried::default();
            };
            let locals = given.iter().cloned().enumerate().collect();
            return self.graph(&anonymous.graph.graph.body, locals);
        }
        let Some((module, declaration)) = call.callee.declaration() else {
            return Carried::default();
        };
        let instance = call.instance;
        let suffix = instance.and_then(|position| self.lowered.instances.at(position));
        let suffix = suffix.map(|instance| instance.suffix.as_str());
        let nodes = self.lowered.nodes.declared((module, declaration), suffix);
        if let Some(node) = nodes.first() {
            for input in &node.inputs {
                let mut designates = node.designates.iter();
                if (input.reference || designates.any(|made| made.local == input.local))
                    && let Some(given) = given.get(input.local)
                {
                    self.name(given, at);
                    if input.reference {
                        self.refer(given, at);
                    }
                }
            }
            return Carried {
                made: node.output.as_ref().is_some_and(|output| output.reference),
                ..Carried::default()
            };
        }
        let id = instance.map_or(BodyId::Declared((module, declaration)), BodyId::Instance);
        let Some(graph) = self.known.get(&id) else {
            return Carried::default();
        };
        for parameter in &graph.named {
            if let Some(given) = given.get(*parameter) {
                self.name(given, at);
            }
        }
        for parameter in &graph.referred {
            if let Some(given) = given.get(*parameter) {
                self.refer(given, at);
            }
        }
        for parameter in &graph.kept {
            if let Some(given) = given.get(*parameter) {
                self.keep(given, at);
            }
        }
        // MAP-7, RED-9. The caller writes what core's own graphs do.
        if self.lowered.program.core() == Some(module)
            && let Some((_, what)) = graph.refused
        {
            self.refuse((at, what));
        }
        let mut made = Carried {
            parameters: BTreeSet::new(),
            ..graph.result.clone()
        };
        for parameter in &graph.result.parameters {
            if let Some(given) = given.get(*parameter) {
                made.join(given);
            }
        }
        made
    }
}

/// What is known of `from`, in a run of steps with `temps` of a graph that has `inputs`.
fn operand(from: &Operand, inputs: &[Carried], temps: &Temps, frame: &Frame) -> Carried {
    let found = match from {
        Operand::Local { local, .. } => frame.locals.get(local),
        Operand::Temp { name, .. } => temps.get(&name.0),
        Operand::Input { index, .. } => inputs.get(*index),
        _ => None,
    };
    found.cloned().unwrap_or_default()
}

/// The same for one that lowering can have refused.
fn taken(
    from: &Result<Operand, Unwritten>,
    inputs: &[Carried],
    temps: &Temps,
    frame: &Frame,
) -> Carried {
    let from = from.as_ref();
    from.map_or_else(
        |_| Carried::default(),
        |from| operand(from, inputs, temps, frame),
    )
}

/// MAP-2. What each parameter of a member of `map` is given.
fn member_inputs(map: &KeyedMap, inputs: &[Carried], temps: &Temps, frame: &Frame) -> Vec<Carried> {
    let members = map.membership();
    let mut first = true;
    let given = map.inputs.iter().map(|input| match &input.source {
        MapSource::Key => Carried::default(),
        MapSource::Split(from) => {
            let entry = taken(&from.binding.from, inputs, temps, frame);
            // MAP-5, MAP-8. Whether each member has an entry here as long as it lives.
            let held = match members {
                Some(Membership::Only | Membership::Joined(Join::Inner)) => true,
                Some(Membership::Joined(Join::Left)) => first,
                Some(Membership::Given | Membership::Joined(Join::Outer)) | None => false,
            };
            first = false;
            if held {
                entry
            } else {
                entry.without(Lost::Missing)
            }
        }
        MapSource::Whole(from) | MapSource::Configured(from) => {
            taken(&from.binding.from, inputs, temps, frame)
        }
        MapSource::Captured(from) => taken(from, inputs, temps, frame),
    });
    given.collect()
}

/// What is known of the argument of `call` at the source position `written`.
fn argument(
    call: &Call,
    written: usize,
    inputs: &[Carried],
    temps: &Temps,
    frame: &Frame,
) -> Carried {
    let mut given = call.inputs.iter();
    let given = given.find(|input| input.written == Some(written));
    given.map_or_else(Carried::default, |input| {
        taken(&input.from, inputs, temps, frame)
    })
}

/// The connection `made` goes where `gives` says.
fn give(gives: Option<&Output>, made: &Carried, temps: &mut Temps, frame: &mut Frame) {
    match gives {
        Some(Output::Var(local)) => frame.locals.entry(*local).or_default().join(made),
        Some(Output::Value { name, .. }) => temps.entry(name.0).or_default().join(made),
        Some(Output::Returned(_)) => frame.returned.join(made),
        None => {}
    }
}
