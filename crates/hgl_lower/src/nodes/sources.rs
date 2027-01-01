//! The body of each source (SOURCE-1), cut where it can wait.
//!
//! A source's body stops at a `yield` and goes on behind it at a later time. So
//! lowering gives it as stages instead of one block: each has statements that run
//! without a stop, and then says what follows. A target that has no coroutine of
//! its own writes the stages as a state machine and decides nothing.
//!
//! ```text
//! while at < n {                 0: then stage 1
//!     at += 1                    1: if `at < n` stage 2, or else stage 3
//!     yield 1us: at              2: `at += 1`, yield `1us: at`, then stage 1
//! }                              3: the end
//! ```
//!
//! What the node is beside its body, its settings, its cells and its hooks, is a
//! [`Node`] as that of any other, with no handler. The hgraph target writes a
//! coroutine and reads the typed body.

use std::collections::{BTreeSet, HashMap};

use hgl_analyser::hir::{Expr, ExprKind, LocalId, Node as Visited, Stmt, walk_statement_nodes};
use hgl_analyser::{LocalKind, Phase, Program};
use hgl_diagnostics::Location;

use super::{Node, NodeId};
use crate::code::{Block, Calls, Lower, Over, Pending, Reads, Returns, Value};
use crate::copies::Copies;
use crate::graphs::{anonymous_captures, parts};
use crate::instances::Instances;
use crate::operations::Operations;

/// Every source of a program, in identity order.
#[derive(Default)]
pub struct Sources(Vec<Source>);

/// One source, or one instance of a generic one (GEN-2).
#[derive(Debug, Clone)]
pub struct Source {
    /// Its interface, its cells and its `start` and `stop`. It has no handler.
    pub node: Node,
    /// Its body. The first evaluation begins with the first stage (SOURCE-2).
    pub stages: Vec<Stage>,
    /// The locals of the body that one stage binds and another reads. They have to
    /// outlive a stage (SOURCE-4). Any other lives in its stage alone.
    pub held: BTreeSet<LocalId>,
    /// A `yield` in a `switch`, which has no stages yet.
    pub refusal: Option<Location>,
}

/// A part of a source's body that runs without a stop.
#[derive(Debug, Clone, Default)]
pub struct Stage {
    /// Its statements. One that leaves ends the source (SOURCE-4).
    pub code: Block,
    /// What follows them.
    pub next: Next,
}

/// What follows the statements of a stage. A `usize` is the place of a stage,
/// except for that of a loop, `nth`.
#[derive(Debug, Clone, Default)]
pub enum Next {
    /// The body is complete (SOURCE-4).
    #[default]
    End,
    /// Another stage.
    Go(usize),
    /// CTRL-10, CTRL-12. One of two.
    Choose {
        /// Evaluated once.
        cond: Box<Value>,
        /// Where it holds.
        then: usize,
        /// Where it does not.
        otherwise: usize,
    },
    /// SOURCE-2. The time is evaluated once, and then the change. The body goes on
    /// at `then` once the change is published, or skipped as past (SOURCE-3).
    Yield {
        /// A `duration` from now, or a `datetime`.
        time: Box<Value>,
        /// A value of the result, or a change of it (TIME-7).
        change: Box<Value>,
        /// The `yield`, at which a failure of its time or of its write is (ERR-17).
        at: Location,
        /// The stage after it.
        then: usize,
    },
    /// CTRL-17. Evaluates what a loop goes through, once, and keeps it.
    Enter {
        /// The number of the loop in the body.
        nth: usize,
        /// The sequence, or the bounds of a range.
        over: Over,
        /// The stage that begins each pass.
        pass: usize,
    },
    /// CTRL-12. Begins the next pass of the loop `nth`, if there is one.
    Pass {
        /// The number of the loop.
        nth: usize,
        /// What the pass binds, in written order.
        binds: Vec<LocalId>,
        /// The first stage of the pass.
        body: usize,
        /// The stage after the last pass.
        after: usize,
    },
}

impl Sources {
    /// The source `declaration`, or its instance of suffix `instance`.
    pub fn get(&self, declaration: (usize, usize), instance: Option<&str>) -> Option<&Source> {
        let key = (declaration, instance);
        self.0
            .binary_search_by(|source| {
                let of = &source.node.of;
                (of.declaration, of.instance.as_deref()).cmp(&key)
            })
            .ok()
            .map(|index| &self.0[index])
    }

    pub(crate) fn of(program: &Program, instances: &Instances, operations: &Operations) -> Self {
        let mut sources = Vec::new();
        let pending = Pending::default();
        for (module, unit) in program.modules.iter().enumerate() {
            for (index, written) in unit.declarations.iter().enumerate() {
                if !unit.is_source(index)
                    || unit.phases.get(index).copied().flatten() != Some(Phase::Node)
                {
                    continue;
                }
                for concrete in instances.concrete(program, module, index) {
                    let of = NodeId {
                        declaration: (module, index),
                        instance: concrete.instance.map(str::to_owned),
                        reads: None,
                    };
                    let copies = Copies::of(program, concrete.body);
                    let calls = Calls::of(instances, operations, &copies, &pending);
                    let lower = Lower::of(program, &concrete, Returns::Publishes, calls);
                    let node = Node::lower(of, written.at, &lower, concrete.expectations);
                    sources.push(Source::of(node, &lower));
                }
            }
        }
        // `get` searches by the same order.
        sources.sort_by(|left, right| left.node.of.cmp(&right.node.of));
        Self(sources)
    }
}

impl Source {
    fn of(node: Node, lower: &Lower) -> Self {
        let mut cut = Cut {
            lower,
            stages: vec![Stage::default()],
            now: 0,
            loops: 0,
            bound: HashMap::new(),
            read: BTreeSet::new(),
            refusal: None,
        };
        for statement in &lower.body.statements {
            if !is_interface(statement, lower) {
                cut.statement(statement);
            }
        }
        let held = cut
            .read
            .iter()
            .filter(|(local, stage)| cut.bound.get(local).is_some_and(|bound| bound != stage))
            .map(|(local, _)| *local)
            .collect();
        Self {
            node,
            stages: cut.stages,
            held,
            refusal: cut.refusal,
        }
    }
}

/// SOURCE-1. Whether `statement` declares something of the node or is a hook, and is no
/// part of the body that yields. [`Node::lower`] reads those.
fn is_interface(statement: &Stmt, lower: &Lower) -> bool {
    match statement {
        Stmt::Inject { .. } | Stmt::Hook { .. } => true,
        Stmt::Declare { local, .. } => matches!(
            lower.body.locals[*local].kind,
            LocalKind::State | LocalKind::Cache
        ),
        _ => false,
    }
}

/// A body while it is cut.
struct Cut<'a> {
    lower: &'a Lower<'a>,
    stages: Vec<Stage>,
    /// The stage that the next statement belongs to.
    now: usize,
    /// How many loops have a number.
    loops: usize,
    /// The stage that binds each local. One in a statement that is not cut is not here.
    bound: HashMap<LocalId, usize>,
    /// Each local that a stage reads, with that stage.
    read: BTreeSet<(LocalId, usize)>,
    refusal: Option<Location>,
}

impl Cut<'_> {
    /// A new stage, which nothing leads to yet.
    fn stage(&mut self) -> usize {
        self.stages.push(Stage::default());
        self.stages.len() - 1
    }

    /// Ends the stage at hand with `next`.
    fn end(&mut self, next: Next) {
        self.stages[self.now].next = next;
    }

    /// The stage at hand evaluates `value`.
    fn evaluates(&mut self, value: &Expr) {
        let (stage, read) = (self.now, &mut self.read);
        value.walk(&mut |part| note(part, stage, read));
    }

    fn statements(&mut self, statements: &[Stmt]) {
        for statement in statements {
            self.statement(statement);
        }
    }

    /// CTRL-10. A branch, or a block that stands as a statement.
    fn block(&mut self, block: &Expr) {
        let (statements, tail) = parts(block);
        self.statements(statements);
        if let Some(tail) = tail {
            self.statement(&Stmt::Expr(tail.clone()));
        }
    }

    fn statement(&mut self, statement: &Stmt) {
        match statement {
            Stmt::Yield {
                time, value, at, ..
            } => {
                self.evaluates(time);
                self.evaluates(value);
                let values = self.lower.values();
                let time = Box::new(values.value(time));
                let change = Box::new(values.value(value));
                let then = self.stage();
                self.end(Next::Yield {
                    time,
                    change,
                    at: *at,
                    then,
                });
                self.now = then;
            }
            // The generator block of a source with a declaration or a hook (SOURCE-1).
            Stmt::Expr(block) if matches!(block.kind, ExprKind::Block { .. }) => self.block(block),
            _ if !yields(statement) => self.whole(statement),
            Stmt::Expr(Expr {
                kind:
                    ExprKind::If {
                        condition,
                        then,
                        otherwise,
                        ..
                    },
                ..
            }) => self.choice(condition, then, otherwise.as_deref()),
            Stmt::While {
                condition, body, ..
            } => self.repeat(condition.as_ref(), body),
            Stmt::For {
                names,
                sequence,
                body,
                ..
            } => self.each(names, sequence, body),
            _ => {
                let at = crate::statement::statement_at(statement, &self.lower.body.locals);
                self.refusal.get_or_insert(at);
            }
        }
    }

    /// A statement with no `yield` in it stays whole.
    fn whole(&mut self, statement: &Stmt) {
        let (stage, read) = (self.now, &mut self.read);
        let statements = std::slice::from_ref(statement);
        walk_statement_nodes(statements, &mut |node| match node {
            Visited::Expression(part) => note(part, stage, read),
            Visited::Statement(Stmt::Assign { local, .. }) => {
                read.insert((*local, stage));
            }
            Visited::Statement(_) => {}
        });
        if let Stmt::Declare { local, .. } = statement {
            self.bound.insert(*local, stage);
        }
        let code = self.lower.block(statements).statements;
        self.stages[stage].code.statements.extend(code);
    }

    fn choice(&mut self, condition: &Expr, then: &Expr, otherwise: Option<&Expr>) {
        self.evaluates(condition);
        let cond = Box::new(self.lower.values().value(condition));
        let from = self.now;
        let mut arm = |block: &Expr| {
            let first = self.stage();
            self.now = first;
            self.block(block);
            (first, self.now)
        };
        let then = arm(then);
        let otherwise = otherwise.map(arm);
        let after = self.stage();
        for (_, last) in otherwise.into_iter().chain([then]) {
            self.stages[last].next = Next::Go(after);
        }
        self.stages[from].next = Next::Choose {
            cond,
            then: then.0,
            otherwise: otherwise.map_or(after, |(first, _)| first),
        };
        self.now = after;
    }

    /// SOURCE-4. A `while`, which repeats without end where it has no condition.
    fn repeat(&mut self, condition: Option<&Expr>, body: &[Stmt]) {
        let test = self.stage();
        self.end(Next::Go(test));
        self.now = test;
        let cond = condition.map(|condition| {
            self.evaluates(condition);
            let cond = Box::new(self.lower.values().value(condition));
            self.now = self.stage();
            (cond, self.now)
        });
        self.statements(body);
        self.end(Next::Go(test));
        let after = self.stage();
        if let Some((cond, then)) = cond {
            self.stages[test].next = Next::Choose {
                cond,
                then,
                otherwise: after,
            };
        }
        self.now = after;
    }

    fn each(&mut self, names: &[LocalId], sequence: &Expr, body: &[Stmt]) {
        self.evaluates(sequence);
        let values = self.lower.values();
        let over = match &sequence.kind {
            ExprKind::Range { lower, upper } => Over::Range {
                from: Box::new(values.value(lower)),
                to: Box::new(values.value(upper)),
            },
            _ => Over::Values {
                value: Box::new(values.value(sequence)),
                temporary: !self.lower.refers(
                    self.lower.program,
                    &self.lower.body.locals,
                    sequence,
                ),
            },
        };
        let nth = self.loops;
        self.loops += 1;
        let pass = self.stage();
        self.end(Next::Enter { nth, over, pass });
        let first = self.stage();
        self.bound.extend(names.iter().map(|&local| (local, pass)));
        self.now = first;
        self.statements(body);
        self.end(Next::Go(pass));
        let after = self.stage();
        self.stages[pass].next = Next::Pass {
            nth,
            binds: names.to_vec(),
            body: first,
            after,
        };
        self.now = after;
    }
}

/// Notes the locals that `part` itself names, with what a function written in place
/// captures (FN-14).
fn note(part: &Expr, stage: usize, read: &mut BTreeSet<(LocalId, usize)>) {
    let captured = anonymous_captures(part).iter().copied();
    read.extend(
        part.named_local()
            .into_iter()
            .chain(captured)
            .map(|local| (local, stage)),
    );
}

/// Whether a `yield` stands in `statement`.
fn yields(statement: &Stmt) -> bool {
    let mut found = false;
    walk_statement_nodes(std::slice::from_ref(statement), &mut |node| {
        found |= matches!(node, Visited::Statement(Stmt::Yield { .. }));
    });
    found
}
