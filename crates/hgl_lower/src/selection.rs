//! A graph's `if` and `switch` over a connection, as a selection: one
//! child graph for each branch, of which the one the key selects runs
//! (CTRL-2, CTRL-3, CTRL-5, CTRL-6, CTRL-13 to CTRL-15). Part of
//! lowering: it reads the analysed program and says, with no target's
//! words, what each selection is; a transpiler prints it.
//!
//! ```text
//! graph statement --[statement]----> steps ending in a Selection --> (target prints)
//! `if` value      --[named_value]--> the same, in its run        --> (target prints)
//! ```
//!
//! A [`Selection`] names its key, what each branch's child takes of the
//! graph around it (the connections whole and the ordinary values as its
//! configuration, CTRL-7), what each child composes, whole, statement by
//! statement as any other run of the graph (`statement`), what the graph does
//! with what the selection gives. Every child is wired with the graph around
//! it, before the run, whether or not it is ever selected (FN-3, FN-9). What
//! a target cannot write of it, a capability a child reads, say, is the
//! target's to report.

use std::borrow::Cow;
use std::cell::OnceCell;
use std::collections::HashMap;
use std::rc::Rc;

use crate::{
    choice::{Block, Choice},
    instances::Instances,
    reasons::{self, Reason},
    statement::{self, Evaluate, Statement},
    wire::{
        self, Builder, KeyedMap, Operand, ProgramId, Reduction, Temp, Wire, readers::Collector,
    },
    work::{Work, note, note_all},
};
use hgl_analyser::hir::{
    Case, Expr, ExprKind, IfInference, LabelValue, Local, LocalId, Node, Stmt,
};
use hgl_analyser::hir::{ValueCategory, walk_block_nodes_if, walk_statement_nodes};
use hgl_analyser::{EndpointShapes as _, Program, Type};
use hgl_diagnostics::Location;

use crate::wired_calls::{acts, matters};

use crate::graphs::{
    ArgumentReturn, alternative_statements, always_returns, argument_arms, assigned_outside,
    block_arm, configured, continued, escaping_writes, expression_always_returns, may_return,
    named_in, nested_return, parts, returning_temporal_if, switch_returns, taken, temporal_return,
};

/// Where a selection is written: what lowering needs of the graph
/// around it.
pub(crate) struct Site<'a> {
    /// The analysed program.
    pub program: &'a Program,
    /// Lowered specializations reached while building a child (FN-17).
    pub instances: &'a Instances,
    /// The locals of the graph's body.
    pub locals: &'a [Local],
    /// The statements of the graph's body, whole: a binding of a `switch`'s
    /// case that they read after the `switch` outlives it (UNIT-12).
    pub statements: &'a [Stmt],
    /// The locals an enclosing `switch` declared around it for its cases
    /// ([`Choice::binds`](crate::choice::Choice::binds)): a case that binds
    /// one assigns it.
    pub hoisted: &'a [LocalId],
    /// The locals that have a value where the selection stands: what a
    /// child may take of the graph (`graphs::taken`).
    pub bound: &'a [usize],
    /// For each local, whether it holds a connection there (CTRL-14: "A
    /// `var` keeps the category of its first value").
    pub is_connection: &'a dyn Fn(usize) -> bool,
    /// ERR-12, ERR-15: collect contextual reads as each consuming node is wired.
    pub readers: &'a Collector,
    /// Whether a composition loop still encloses this selection after pass expansion.
    pub unrolled: bool,
    /// FN-7: the enclosing function's result, unchanged through child
    /// selections. Each child carries its own outputs in `Graph::gives`.
    pub result: Option<&'a Type>,
    /// The passes that a graph's returning loops may be written out as
    /// ([`GraphBody`](crate::body::GraphBody)).
    pub passes: usize,
}

/// Which statement a selection is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Form {
    /// An `if` over a connection.
    If,
    /// A `switch` over a connection.
    Switch,
}

impl Form {
    /// The statement's keyword in HGL.
    pub fn keyword(self) -> &'static str {
        match self {
            Form::If => "if",
            Form::Switch => "switch",
        }
    }
}

/// What selects a branch.
#[derive(Debug, Clone)]
pub enum Key {
    /// The condition's value, a branch of an `if`.
    Condition(bool),
    /// A `case` label of a `switch`, a typed source constant, and the value it
    /// comes to, by which labels are compared (CTRL-6). There is none where the
    /// analyser could not resolve it.
    Label(Box<Expr>, Option<LabelValue>),
    /// `default`: any value no label has.
    Default,
    /// A value no label has, in a `switch` with no `default`: the branch
    /// fails (CTRL-6: "An unmatched selector uses default or fails").
    Unmatched,
}

/// Where one separately typed connection goes (CTRL-4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Output {
    /// The new binding of an outer local, whose type is in the body's locals.
    Var(usize),
    /// The enclosing graph's return connection.
    Returned(Type),
    /// The connection of a consumed expression.
    Value {
        /// The single use after this step.
        name: Temp,
        /// The connection's type.
        ty: Type,
    },
}

impl Output {
    /// The type of this connection in the enclosing body.
    pub fn ty<'a>(&'a self, locals: &'a [Local]) -> &'a Type {
        match self {
            Self::Var(local) => &locals[*local].ty,
            Self::Returned(ty) | Self::Value { ty, .. } => ty,
        }
    }
}

/// The common boundary of the children of a selection (CTRL-7).
#[derive(Debug, Clone)]
pub struct Captures {
    /// Connections bound whole at the graph boundary (CTRL-7).
    pub inputs: Vec<usize>,
    /// Ordinary configuration in local order, excluding the live store.
    pub configured: Vec<usize>,
    /// All outer names of the run's store, which each child binds as it is
    /// wired (FN-9, CRUN-7).
    pub stores: Vec<usize>,
}

/// Ordered graph wiring and what it gives to its enclosing graph.
#[derive(Debug, Clone)]
pub struct Graph {
    /// The child boundary, shared by all arms of the same selection.
    pub captures: Rc<Captures>,
    /// Its statements, in source order. A selection's branch that gives
    /// something has a last one of its own, in which [`Branch::sources`] are
    /// taken. The graph of a map, a reduction or a capture is one call
    /// ([`Graph::call`]).
    pub body: Vec<Statement>,
    /// Connections the graph gives (CTRL-4).
    pub gives: Vec<Output>,
    /// FN-3: true where this graph holds a sink — calls a node with no result,
    /// makes a call that sends to a service or an adaptor, or holds a child or
    /// calls a graph for which `holds_sink` is true.
    pub holds_sink: bool,
    /// GEN-39e, FN-3: the programs in which this graph holds a sink only
    /// through what a dispatch call in it can choose there. Empty where
    /// [`Graph::holds_sink`] is true.
    pub holds_sink_in: Vec<ProgramId>,
}

impl Graph {
    /// FN-3: whether this graph holds a sink where `program` wires it.
    pub fn holds_sink_for(&self, program: ProgramId) -> bool {
        self.holds_sink || self.holds_sink_in.contains(&program)
    }

    /// The terminal wire of a map, reduction or capture child and the
    /// producers before it (MAP-1, RED-5, ERR-7). A result conversion
    /// can follow the child's call (GEN-6d).
    ///
    /// # Panics
    ///
    /// Where the graph is a selection's branch.
    pub fn call(&self) -> (&[Step], &Wire) {
        let [Statement { steps, .. }] = self.body.as_slice() else {
            unreachable!("a called child is one statement")
        };
        let Some((Step::Wire(call), producers)) = steps.split_last() else {
            unreachable!("a called child ends in a wire")
        };
        (producers, call)
    }
}

/// A step in a graph.
#[derive(Debug, Clone)]
pub enum Step {
    /// One connection made or named (FN-3).
    Wire(Wire),
    /// One child per key or position (MAP-1, MAP-6).
    KeyedMap(Box<KeyedMap>),
    /// A child combining the accumulator and each valid member (RED-5).
    Reduction(Box<Reduction>),
    /// Runtime selection of one child graph (CTRL-2, CTRL-15).
    Selection(Selection),
    /// Composition passes in this graph (CTRL-7, CTRL-15).
    Each(crate::each::Each),
    /// An ordinary statement, evaluated as the graph is built (FN-3, FN-9).
    Evaluate(Evaluate),
    /// An `if` or a `switch` over an ordinary value: one arm is composed
    /// (CTRL-1, CTRL-11, CTRL-15).
    Choice(Choice),
    /// A block in this graph (CTRL-10).
    Block(Block),
    /// `var sum: f64` of a connection, given on each path later (CTRL-14).
    Reserve(LocalId),
    /// A bare `return` (FN-7, CTRL-5).
    Leave,
    /// A statement lowering does not express, reported where it stands.
    Refused {
        /// What and where.
        error: wire::Unwritten,
        /// Ordinary values evaluated before it: a `switch`'s labels (CTRL-6).
        first: Vec<Expr>,
    },
}

impl Step {
    /// The single temporary given to a later operand, alongside any
    /// rebindings a selection makes (CTRL-4).
    pub fn temp(&self) -> Option<Temp> {
        let outputs = match self {
            Self::Wire(wire) => wire.gives.as_slice(),
            Self::KeyedMap(map) => map.gives.as_slice(),
            Self::Reduction(reduction) => std::slice::from_ref(&reduction.gives),
            Self::Selection(selection) => &selection.gives,
            Self::Each(each) => std::slice::from_ref(&each.entry.as_ref()?.gives),
            Self::Choice(choice) => choice.gives.as_slice(),
            Self::Block(block) => block.gives.as_slice(),
            Self::Evaluate(_) | Self::Reserve(_) | Self::Leave | Self::Refused { .. } => {
                return None;
            }
        };
        outputs.iter().find_map(|output| match output {
            Output::Value { name, .. } => Some(*name),
            _ => None,
        })
    }
}

/// ERR-7: a connection of a `capture` in the graph around that a branch
/// reads. The whole capture has no type, so a branch takes the connection.
#[derive(Debug, Clone)]
pub struct CapturedField {
    /// The local that holds the capture, one of the boundary's inputs.
    pub capture: usize,
    /// True for `.error`, false for `.value`.
    pub error: bool,
    /// The connection's type.
    pub ty: Type,
}

/// Adds to `fields` the connection of a named capture that `node` reads.
fn captured_field(node: hgl_analyser::hir::Node, fields: &mut Vec<CapturedField>) {
    let hgl_analyser::hir::Node::Expression(Expr {
        kind: ExprKind::Captured { capture, error },
        ty,
        ..
    }) = node
    else {
        return;
    };
    let (ExprKind::Local(local) | ExprKind::Narrowed(local)) = capture.kind else {
        return;
    };
    let read = (local, *error);
    if fields.iter().all(|f| (f.capture, f.error) != read) {
        fields.push(CapturedField {
            capture: local,
            error: *error,
            ty: ty.clone(),
        });
    }
}

/// A runtime selection over a connection (CTRL-2, CTRL-15). Its branches
/// share a boundary so any one of them can be selected by the same key.
#[derive(Debug, Clone)]
pub struct Selection {
    /// The HGL construct this step implements.
    pub form: Form,
    /// The connection selecting a child, or its refusal, which stands as a
    /// step before this one.
    pub key: Operand,
    /// The key's type, that of the labels (CTRL-6).
    pub key_ty: Type,
    /// Where the key is written.
    pub key_at: Location,
    /// Evaluating the key assigns an outer binding before the child captures it.
    pub key_assigns: bool,
    /// The source location of the selection.
    pub at: Location,
    /// Connections, configuration and store aliases shared by its children.
    pub captures: Rc<Captures>,
    /// The connections the branches read of each input that is a `capture`,
    /// `.value` before `.error` (ERR-7).
    pub fields: Vec<CapturedField>,
    /// Connections the selection gives the enclosing graph.
    pub gives: Vec<Output>,
    /// Set where a target has to see that wiring evaluates each statement of
    /// the branches and after them once, and in the order written (FN-3,
    /// CTRL-5).
    pub shared: Option<Shared>,
    /// Child graphs in source order, including a fallback for a switch.
    pub branches: Vec<Branch>,
}

/// How the calls that wiring makes once stand in the branches of a returning
/// selection and after it (`wired_calls`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shared {
    /// What marks the copies of what follows
    /// ([`Block::shared`](crate::choice::Block::shared)).
    pub mark: Location,
    /// Whether a branch after the first that goes on has such a call of its own.
    /// It comes before what follows, which the first one's graph ends with. True
    /// too where `settles` names a binding, whose struct each such branch says.
    pub rehearsed: bool,
    /// The connections with a plain abstract struct in them that the branches bind
    /// and what follows reads, where it is reached in more than one way. After the
    /// selection each is one connection (CTRL-14), so a copy knows no more of its
    /// struct than what all that reach it have in common (TIME-9a.1).
    pub settles: Vec<LocalId>,
}

/// FN-3, CTRL-6: a covered default may return while wiring without
/// returning from the parent or supplying any of the selection's outputs.
#[derive(Debug, Clone)]
pub struct DiscardedReturn {
    /// The enclosing graph's result type, absent in a sink.
    pub result: Option<Type>,
}

/// A child graph and the key that starts it.
#[derive(Debug, Clone)]
pub struct Branch {
    /// What selects the branch.
    pub key: Key,
    /// Returns scoped to the wiring of this child alone (CTRL-6).
    pub discarded: Option<DiscardedReturn>,
    /// The complete child graph.
    pub body: Graph,
    /// Outer variables needing storage inside the child: first bindings, and
    /// ordinary variables carried by value into a returning continuation (CTRL-5).
    pub declares: Vec<usize>,
    /// Sources for the ordered outputs, taken in the last statement of the
    /// body. One the source does not write is a silent connection there
    /// ([`Statement::silent`], CTRL-3). Returning and unmatched arms
    /// terminate in their statements or failure and have no sources here.
    pub sources: Vec<Operand>,
}

impl Branch {
    /// FN-3: isolate the wiring that can return from the final statement
    /// supplying silent outputs to a selection (CTRL-3, CTRL-6).
    pub fn split_wiring(&self) -> (&[Statement], &[Statement]) {
        let body = self.body.body.as_slice();
        if self.discarded.is_some() {
            body.split_at(body.len() - usize::from(!self.sources.is_empty()))
        } else {
            (&[], body)
        }
    }

    /// CTRL-3: true where the branch does no work and gives no value, as that
    /// of an `if` with no `else` while the condition is false.
    pub fn idle(&self) -> bool {
        match (self.body.body.as_slice(), self.sources.as_slice()) {
            ([], []) => true,
            ([last], [source]) => last.steps.len() == 1 && last.silent(source),
            _ => false,
        }
    }
}

/// A form lowering does not express yet, and where.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Unwritten {
    /// Where it is.
    pub at: Location,
    /// What it is, as a noun phrase.
    pub reason: &'static Reason,
}

/// One branch while it is lowered: what selects it, its statements, and
/// what it gives after them.
struct Pending {
    // CTRL-6, FN-3: a covered default wires, but supplies no assignments.
    wiring_only: bool,
    key: Key,
    statements: Vec<Stmt>,
    value: Option<Expr>,
}

/// What [`statement`] says a statement is.
pub(crate) enum Selected {
    /// Its steps, and whether the statements after it are in them (CTRL-5).
    Steps(Vec<Step>, bool),
    /// The statement rewritten with the statements after it in its arms
    /// (CTRL-5, CTRL-14), which stands for them all.
    Again(Box<Stmt>),
}

/// What `statement`, a statement of a graph followed by `rest`, is where it
/// selects at runtime, is a loop, or holds a return that does. `None` for
/// any other. `case_reads` checks later uses in the same lexical scope,
/// including a comprehension entry or branch result (UNIT-12, EXPR-17).
/// `in_value` is [`statement::lower`]'s.
pub(crate) fn statement(
    site: &Site,
    statement: &Stmt,
    rest: &[Stmt],
    case_reads: Option<&dyn Fn(LocalId) -> bool>,
    in_value: bool,
) -> Option<Selected> {
    // CTRL-5, CTRL-10: the block's tail supplies the original statement
    // before the rest of the graph, in the same run as the returning branch.
    if let Some((at, arm)) = block_arm(statement) {
        let statements = continue_block(site.program, arm, rest, at);
        return Some(Selected::Again(Box::new(statement_block(statements, at))));
    }
    match statement {
        Stmt::For {
            names,
            sequence,
            body,
            at,
        } => {
            let steps = crate::each::lower(site, (names, sequence, body), in_value, *at)
                .unwrap_or_else(|unwritten| refused(unwritten, Vec::new()));
            Some(Selected::Steps(steps, false))
        }
        // An `if` over a connection that stands as a statement.
        Stmt::Expr(Expr {
            kind:
                ExprKind::If {
                    condition,
                    then,
                    otherwise,
                    ..
                },
            at,
            ..
        }) if condition.is_connection() => {
            // Each branch's statements; an `else if` is the one statement
            // of the `else`.
            let branches = vec![
                (Key::Condition(true), alternative_statements(Some(then))),
                (
                    Key::Condition(false),
                    alternative_statements(otherwise.as_deref()),
                ),
            ];
            if branches
                .iter()
                .any(|(_, statements)| may_return(statements))
            {
                let lowered = returned(site, (condition, Form::If), branches, rest, *at);
                return Some(Selected::Steps(selected(lowered, Vec::new()), true));
            }
            let lowered = assigned(site, (condition, Form::If), branches, false, *at);
            Some(Selected::Steps(selected(lowered, Vec::new()), false))
        }
        // CTRL-15: "over a connection each case is a child graph selected
        // at runtime".
        Stmt::Switch {
            selector,
            cases,
            default,
            covered,
            at,
        } if selector.is_connection() => {
            // CTRL-6: the labels precede the branches, so what is wrong with
            // one is reported even where the selection is refused.
            let labels = || cases.iter().map(|case| case.label.clone()).collect();
            let mut branches: Vec<(Key, Vec<Stmt>)> = cases
                .iter()
                .map(|case| {
                    let label = Box::new(case.label.clone());
                    (Key::Label(label, case.value.clone()), case.body.clone())
                })
                .collect();
            // CTRL-6: only reachable returns take the continuation.
            let returns = switch_returns(cases, default.as_deref(), *covered);
            // FN-3, FN-9: even an unreachable temporal default wires once.
            match default {
                Some(body) if *covered => branches.push((
                    Key::Default,
                    wired_default(site.program, body, returns, *at),
                )),
                Some(body) => branches.push((Key::Default, body.clone())),
                None => branches.push((Key::Unmatched, Vec::new())),
            }
            if returns {
                let lowered = returned(site, (selector, Form::Switch), branches, rest, *at);
                return Some(Selected::Steps(selected(lowered, labels()), true));
            }
            // UNIT-12: "A `switch` case has no scope of its own: its
            // statements bind in the block around the `switch`". A case
            // here is a graph of its own, so a binding of one that is read
            // after the `switch` is not expressed yet.
            let mut bound = Vec::new();
            crate::choice::case_bindings(std::slice::from_ref(statement), true, &mut bound);
            let outlives = case_reads.is_some_and(|reads| bound.into_iter().any(reads));
            if outlives {
                let unwritten = Unwritten {
                    at: *at,
                    reason: &reasons::CASE_BINDING,
                };
                return Some(Selected::Steps(refused(unwritten, labels()), true));
            }
            let lowered = assigned(site, (selector, Form::Switch), branches, *covered, *at);
            Some(Selected::Steps(selected(lowered, labels()), false))
        }
        // A `let` or a `var` given the value of an `if` over a connection,
        // a branch of which returns from the graph.
        Stmt::Declare {
            local,
            value:
                Some(
                    value @ Expr {
                        kind:
                            ExprKind::If {
                                condition,
                                then,
                                otherwise,
                                ..
                            },
                        at,
                        ..
                    },
                ),
        } if returning_temporal_if(value) => {
            let branches = [Some(parts(then)), otherwise.as_deref().map(parts)];
            let lowered = returned_value(site, (condition, *local, *at), branches, rest);
            Some(Selected::Steps(selected(lowered, Vec::new()), true))
        }
        // CTRL-5, CTRL-14: a returning selection inside a statement block
        // needs its dropped tail and the statements reached after the block.
        Stmt::Expr(
            block @ Expr {
                kind: ExprKind::Block { .. },
                ..
            },
        ) if !rest.is_empty() && temporal_return(std::slice::from_ref(statement)) => {
            let statements = continue_block(
                site.program,
                alternative_statements(Some(block)),
                rest,
                block.at,
            );
            Some(Selected::Again(Box::new(statement_block(
                statements, block.at,
            ))))
        }
        // An `if` over an ordinary value that stands as a statement, with
        // a returning temporal selection in a branch: what follows it is
        // written in each branch, so that the one in it has its other path
        // (CTRL-5).
        Stmt::Expr(
            whole @ Expr {
                kind:
                    ExprKind::If {
                        condition,
                        then,
                        otherwise,
                        ..
                    },
                ..
            },
        ) if !rest.is_empty()
            && (nested_return(site.program, &alternative_statements(Some(then)))
                || nested_return(site.program, &alternative_statements(otherwise.as_deref()))) =>
        {
            let block = |statements: Vec<Stmt>| {
                Box::new(Expr {
                    kind: ExprKind::Block {
                        statements,
                        value: None,
                        returns: false,
                    },
                    ty: whole.ty.clone(),
                    at: whole.at,
                    category: ValueCategory::Value,
                    widened: false,
                })
            };
            let then = continue_block(
                site.program,
                alternative_statements(Some(then)),
                rest,
                whole.at,
            );
            let other = continue_block(
                site.program,
                alternative_statements(otherwise.as_deref()),
                rest,
                whole.at,
            );
            let again = Stmt::Expr(Expr {
                kind: ExprKind::If {
                    condition: condition.clone(),
                    then: block(then),
                    otherwise: Some(block(other)),
                    inference: IfInference::None,
                },
                ..whole.clone()
            });
            Some(Selected::Again(Box::new(again)))
        }
        // The same of a `switch` over an ordinary value (CTRL-15: it
        // "composes the one case selected").
        Stmt::Switch {
            selector,
            cases,
            default,
            covered,
            at,
        } if !rest.is_empty()
            && (cases
                .iter()
                .any(|case| nested_return(site.program, &case.body))
                || !covered
                    && default
                        .as_deref()
                        .is_some_and(|default| nested_return(site.program, default))) =>
        {
            let again = Stmt::Switch {
                selector: selector.clone(),
                covered: *covered,
                cases: cases
                    .iter()
                    .map(|case| Case {
                        label: case.label.clone(),
                        value: case.value.clone(),
                        body: continued(site.program, &case.body, rest),
                    })
                    .collect(),
                // CTRL-6: with no `default`, a selector no case has fails,
                // and nothing follows.
                default: default
                    .as_deref()
                    .filter(|_| !covered)
                    .map(|statements| continued(site.program, statements, rest)),
                at: *at,
            };
            Some(Selected::Again(Box::new(again)))
        }
        _ => match argument_arms(site.program, statement) {
            // CTRL-5, CTRL-14: a returning `if` given as an argument
            // stands as a statement, each branch followed by the statement
            // with that branch's value in its place, and then by `rest`.
            Some(ArgumentReturn {
                at,
                condition,
                arms,
                // `each::expand` has given one that has to be held its `let`.
                held: false,
                ..
            }) => {
                let block = |statements: Vec<Stmt>| {
                    Box::new(Expr {
                        kind: ExprKind::Block {
                            statements,
                            value: None,
                            returns: false,
                        },
                        ty: Type::Unknown,
                        category: ValueCategory::Value,
                        at,
                        widened: false,
                    })
                };
                let [then, other] = arms.map(|arm| continue_block(site.program, arm, rest, at));
                // A run of its own, so the `if` is lowered as a selection.
                let selected = Stmt::Expr(Expr {
                    kind: ExprKind::If {
                        condition: Box::new(condition.clone()),
                        then: block(then),
                        otherwise: Some(block(other)),
                        inference: IfInference::None,
                    },
                    ty: Type::Unknown,
                    category: ValueCategory::Value,
                    at,
                    widened: false,
                });
                Some(Selected::Again(Box::new(statement_block(
                    vec![selected],
                    at,
                ))))
            }
            _ => None,
        },
    }
}

/// CTRL-6, CTRL-14: close a returning child with silence. The default
/// wires its own nested continuations and never inherits the parent tail.
pub(crate) fn wired_default(
    program: &Program,
    body: &[Stmt],
    returns: bool,
    at: Location,
) -> Vec<Stmt> {
    let mut arm = body.to_vec();
    if (returns || may_return(body)) && !always_returns(program, body) {
        arm.push(Stmt::Return { value: None, at });
    }
    arm
}

/// CTRL-5, CTRL-14: the statement lists into each of which [`statement`]
/// writes what follows `statement`, where they reach their end; `None`
/// where what follows is written once, after it. This follows the cases
/// of [`statement`] in its order, so that pass expansion can count the
/// copies a continuation makes before it is written (#1503).
pub(crate) fn continuation_arms(program: &Program, statement: &Stmt) -> Option<Vec<Vec<Stmt>>> {
    if let Some((_, arm)) = block_arm(statement) {
        return Some(vec![arm]);
    }
    let nested = |arm: &Vec<Stmt>| nested_return(program, arm);
    match statement {
        Stmt::Expr(Expr {
            kind:
                ExprKind::If {
                    condition,
                    then,
                    otherwise,
                    ..
                },
            ..
        }) => {
            let arms = vec![
                alternative_statements(Some(then)),
                alternative_statements(otherwise.as_deref()),
            ];
            let takes = match condition.is_connection() {
                true => arms.iter().any(|arm| may_return(arm)),
                false => arms.iter().any(nested),
            };
            takes.then_some(arms)
        }
        Stmt::Switch {
            selector,
            cases,
            default,
            covered,
            at,
        } => {
            // CTRL-6: with no `default`, an unmatched selector fails and
            // continues nowhere.
            let mut arms: Vec<_> = cases
                .iter()
                .map(|case| case.body.clone())
                .chain(default.iter().filter(|_| !*covered).cloned())
                .collect();
            let takes = match selector.is_connection() {
                true => switch_returns(cases, default.as_deref(), *covered),
                false => arms.iter().any(nested),
            };
            if takes
                && selector.is_connection()
                && *covered
                && let Some(body) = default
            {
                arms.push(wired_default(program, body, true, *at));
            }
            takes.then_some(arms)
        }
        Stmt::Declare {
            local,
            value:
                Some(
                    value @ Expr {
                        kind:
                            ExprKind::If {
                                then, otherwise, ..
                            },
                        ..
                    },
                ),
        } if returning_temporal_if(value) => Some(
            [Some(then.as_ref()), otherwise.as_deref()]
                .into_iter()
                .map(|branch| {
                    let (statements, value) = branch.map_or((&[][..], None), parts);
                    let mut arm = statements.to_vec();
                    if always_returns(program, statements) {
                        return arm;
                    }
                    arm.extend(value.map(|value| Stmt::Declare {
                        local: *local,
                        value: Some(value.clone()),
                    }));
                    arm
                })
                .collect(),
        ),
        Stmt::Expr(
            block @ Expr {
                kind: ExprKind::Block { .. },
                ..
            },
        ) if temporal_return(std::slice::from_ref(statement)) => {
            Some(vec![alternative_statements(Some(block))])
        }
        _ => argument_arms(program, statement).map(|found| found.arms.to_vec()),
    }
}

/// CTRL-5, UNIT-12: a continuing arm can capture a block local. Put the
/// outer statements in their own scope so they can reuse that local's name.
fn continue_block(
    program: &Program,
    mut statements: Vec<Stmt>,
    rest: &[Stmt],
    at: Location,
) -> Vec<Stmt> {
    if !rest.is_empty() && !always_returns(program, &statements) {
        match rest {
            // A lone return binds no names. An existing block already scopes its names.
            [
                Stmt::Return { .. }
                | Stmt::Expr(Expr {
                    kind: ExprKind::Block { .. },
                    ..
                }),
            ] => {
                statements.extend_from_slice(rest);
            }
            _ => statements.push(statement_block(rest.to_vec(), at)),
        }
    }
    statements
}

/// CTRL-5, FN-3: what the selection at `at` does so that wiring evaluates each
/// statement once and in the order written: `own` are the statements of its
/// branches in their order, less what follows the selection, `None` for one that
/// has none, and `rest` is what follows. With it, `rest` as the one block that
/// each branch that goes on has a copy of, marked, where it is not such a block
/// already, of a selection around this one. `None` where nothing in `rest` can
/// tell: see [`acts`] and [`matters`].
fn shared(
    site: &Site,
    own: &[Option<&[Stmt]>],
    rest: &[Stmt],
    at: Location,
) -> (Option<Shared>, Option<Vec<Stmt>>) {
    let program = site.program;
    let goes_on = |own: &Option<&[Stmt]>| own.is_some_and(|own| !always_returns(program, own));
    let Some(first) = own.iter().position(goes_on) else {
        return (None, None);
    };
    let copies = own.iter().filter(|own| goes_on(own)).count();
    let mut settles = settled(site, own, rest);
    // A failure of either keeps what is written after it from showing.
    let rehearsed = copies > 1 && !settles.is_empty()
        || matters(program, rest)
            && own[first + 1..]
                .iter()
                .flatten()
                .any(|own| matters(program, own));
    if copies == 1 && !settles.is_empty() && own.iter().flatten().all(|own| ways(program, own) < 2)
    {
        settles.clear();
    }
    let marked = matches!(rest, [lone] if shared_block(lone).is_some());
    let mark = shared_mark(at);
    if marked {
        // The selection that made the block settles them.
        settles.clear();
    }
    let shared = (rehearsed || (copies > 1 && !marked && acts(program, rest))).then_some(Shared {
        mark,
        rehearsed,
        settles,
    });
    let block = shared
        .as_ref()
        .filter(|_| !marked)
        .map(|_| vec![statement_block(rest.to_vec(), mark)]);
    (shared, block)
}

/// CTRL-14, TIME-9a.1: the connections with a plain abstract struct in them that
/// `own`, the branches of a selection, bind on a path that goes on to `rest`, what
/// follows it, and that `rest` reads.
fn settled(site: &Site, own: &[Option<&[Stmt]>], rest: &[Stmt]) -> Vec<LocalId> {
    let mut bound = Vec::new();
    for own in own.iter().flatten() {
        bound_going_on(site.program, own, None, &mut bound);
    }
    bound.retain(|&local| {
        (site.is_connection)(local) && site.locals[local].ty.has_abstract_endpoint(site.program)
    });
    if !bound.is_empty() {
        let (mut read, mut declared) = (Vec::new(), Vec::new());
        walk_statement_nodes(rest, &mut |node| named_in(node, &mut read, &mut declared));
        bound.retain(|local| read.contains(local));
        bound.sort_unstable();
        bound.dedup();
    }
    bound
}

/// CTRL-5: adds to `bound` what `statements` and then `value` bind, less what each
/// nested branch that always returns does: nothing after such a branch sees it.
fn bound_going_on(
    program: &Program,
    statements: &[Stmt],
    value: Option<&Expr>,
    bound: &mut Vec<LocalId>,
) {
    if always_returns(program, statements) {
        return;
    }
    walk_block_nodes_if(statements, value, &mut |node| match node {
        Node::Expression(expr) => !expression_always_returns(program, expr),
        Node::Statement(Stmt::Switch {
            selector,
            cases,
            default,
            covered,
            ..
        }) => {
            bound_going_on(program, &[], Some(selector), bound);
            for body in cases
                .iter()
                .map(|case| &case.body)
                .chain(default.iter().filter(|_| !covered))
            {
                bound_going_on(program, body, None, bound);
            }
            false
        }
        Node::Statement(statement) => {
            bound.extend(match statement {
                Stmt::Declare { local, .. } | Stmt::Assign { local, .. } => Some(*local),
                Stmt::AssignPlace { place, .. } => place.place_root().local_read(),
                _ => None,
            });
            true
        }
    });
}

/// CTRL-5: in how many ways, two standing for more, the statements after
/// `statements` can be reached in one run: a temporal selection with a `return`
/// has its branches each give one, and of an ordinary one a single arm is wired.
fn ways(program: &Program, statements: &[Stmt]) -> usize {
    let mut ways = 1;
    for statement in statements {
        let ordinary = match statement {
            Stmt::Return { .. } => return 0,
            Stmt::Expr(Expr {
                kind: ExprKind::If { condition, .. },
                ..
            }) => !condition.is_connection(),
            Stmt::Switch { selector, .. } => !selector.is_connection(),
            _ => false,
        };
        if let Some(arms) = continuation_arms(program, statement) {
            let arms = arms.iter().map(|arm| self::ways(program, arm));
            ways *= if ordinary {
                arms.max().unwrap_or(0)
            } else {
                arms.sum()
            };
        }
        ways = ways.min(2);
    }
    ways
}

/// What marks the copies of what follows the selection at `at`: the empty
/// place where it begins, which no written block has.
fn shared_mark(at: Location) -> Location {
    let mut mark = at;
    mark.span.end = mark.span.start;
    mark
}

/// The mark of `statement` where it is a copy that [`shared_rest`] made.
pub(crate) fn shared_block(statement: &Stmt) -> Option<Location> {
    match statement {
        Stmt::Expr(Expr {
            kind: ExprKind::Block { value: None, .. },
            ty: Type::Unknown,
            at,
            ..
        }) if at.span.start == at.span.end => Some(*at),
        _ => None,
    }
}

/// A statement block whose statements produce no trailing value (UNIT-12).
fn statement_block(statements: Vec<Stmt>, at: Location) -> Stmt {
    Stmt::Expr(Expr {
        kind: ExprKind::Block {
            statements,
            value: None,
            returns: false,
        },
        ty: Type::Unknown,
        category: ValueCategory::Value,
        at,
        widened: false,
    })
}

/// The `if` `value` over a connection, whose value is used (CTRL-13):
/// "It is a connection when its condition is one ... With no `else`,
/// under a temporal condition it is a connection of `T` that never ticks
/// while the condition is false (CTRL-3)". `None` where `value` is no
/// `if` over a connection. It is the last step of the run `builder` lowers,
/// whose earlier arguments may already have bound locals (EXPR-2).
pub(crate) fn named_value(
    builder: &mut Builder,
    value: &Expr,
) -> Option<Result<Operand, Unwritten>> {
    let ExprKind::If {
        condition,
        then,
        otherwise,
        ..
    } = &value.kind
    else {
        return None;
    };
    if !condition.is_connection() {
        return None;
    }
    if returning_temporal_if(value) {
        return Some(Err(Unwritten {
            at: value.at,
            reason: &reasons::VALUE_RETURN,
        }));
    }
    let (then_statements, then_value) = parts(then);
    let other = otherwise.as_deref().map(parts);
    let branches = vec![
        Pending {
            wiring_only: false,
            key: Key::Condition(true),
            statements: then_statements.to_vec(),
            value: then_value.cloned(),
        },
        Pending {
            wiring_only: false,
            key: Key::Condition(false),
            statements: other.map_or(Vec::new(), |(statements, _)| statements.to_vec()),
            value: other.and_then(|(_, value)| value.cloned()),
        },
    ];
    let lowered = selection(
        builder,
        (condition, Form::If),
        branches,
        // The key's producers decide the name.
        |name| {
            (
                Some(Output::Value {
                    name,
                    ty: value.ty.clone(),
                }),
                false,
            )
        },
        value.at,
    );
    Some(lowered.map(|name| Operand::Temp { name }))
}

/// The steps of a selection that stands as a statement. `first` is what the
/// target evaluates before it reports one lowering refuses.
fn selected(lowered: Result<Vec<Step>, Unwritten>, first: Vec<Expr>) -> Vec<Step> {
    lowered.unwrap_or_else(|unwritten| refused(unwritten, first))
}

fn refused(unwritten: Unwritten, first: Vec<Expr>) -> Vec<Step> {
    vec![Step::Refused {
        error: wire::Unwritten::new(unwritten.at, unwritten.reason),
        first,
    }]
}

/// True where this step refuses an escaping case binding, including inside
/// an ordinary switch, whose case shares the enclosing lexical scope (UNIT-12).
pub(crate) fn refuses_case_binding(step: &Step) -> bool {
    match step {
        Step::Refused { error, .. } => error.reason == &reasons::CASE_BINDING,
        Step::Choice(choice) if choice.form == Form::Switch => choice.arms.iter().any(|arm| {
            arm.body
                .last()
                .is_some_and(|last| last.steps.iter().any(refuses_case_binding))
        }),
        _ => false,
    }
}

/// Tests whether a case binding is used at or after a statement position
/// (UNIT-12). The first lookup indexes the whole list, shared by every suffix.
/// The tail, if any, follows the last statement.
pub(crate) fn case_binding_reads<'a>(
    statements: &'a [Stmt],
    tail: Option<&'a Expr>,
) -> impl Fn(usize, LocalId) -> bool + 'a {
    last_reads(statements.iter(), statements.len(), tail)
}

/// [`case_binding_reads`] over the lists of `segments`, one after another. A
/// position counts the statements of all before it.
pub(crate) fn case_binding_reads_in<'a>(
    segments: &'a [&'a [Stmt]],
) -> impl Fn(usize, LocalId) -> bool + 'a {
    let count = segments.iter().map(|segment| segment.len()).sum();
    last_reads(segments.iter().copied().flatten(), count, None)
}

/// [`case_binding_reads`] of the `count` statements that `statements` gives.
/// Nothing is allocated before the first lookup.
fn last_reads<'a>(
    statements: impl Iterator<Item = &'a Stmt> + Clone + 'a,
    count: usize,
    tail: Option<&'a Expr>,
) -> impl Fn(usize, LocalId) -> bool + 'a {
    let last_uses = OnceCell::new();
    move |first, local| {
        note(Work::CaseRead);
        first < count + usize::from(tail.is_some())
            && last_uses
                .get_or_init(|| {
                    let mut read = Vec::new();
                    let mut declared = Vec::new();
                    let mut last = HashMap::new();
                    let mut index = |position, statements, tail| {
                        walk_block_nodes_if(statements, tail, &mut |node| {
                            named_in(node, &mut read, &mut declared);
                            true
                        });
                        last.extend(read.drain(..).map(|local| (local, position)));
                        declared.clear();
                    };
                    for (position, statement) in statements.clone().enumerate() {
                        #[cfg(test)]
                        CASE_READ_STATEMENT_VISITS.with(|visits| visits.set(visits.get() + 1));
                        index(position, std::slice::from_ref(statement), None);
                    }
                    if let Some(tail) = tail {
                        index(count, &[], Some(tail));
                    }
                    last
                })
                .get(&local)
                .is_some_and(|&position| position >= first)
    }
}

#[cfg(test)]
std::thread_local! {
    /// Statement roots visited while building case-binding use indexes.
    pub(crate) static CASE_READ_STATEMENT_VISITS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// An `if` or a `switch` over the connection `key` that stands as a
/// statement and has a `return` in a branch. CTRL-14: "A `return value`
/// in a branch of a temporal `if` makes the graph's result that value
/// while the branch is selected and the continuation's otherwise": each
/// branch is its statements and then `rest`, where it reaches them, and
/// the graph returns what the selection gives. CTRL-5: "Work after a
/// conditional early return belongs to the non-returning continuation and
/// its lifetime": in a graph with no result the selection gives nothing,
/// and a branch that returns composes nothing after its `return`.
fn returned(
    site: &Site,
    (key, form): (&Expr, Form),
    branches: Vec<(Key, Vec<Stmt>)>,
    rest: &[Stmt],
    at: Location,
) -> Result<Vec<Step>, Unwritten> {
    // CTRL-5: fixed positions and resolved ranges have already exposed their
    // later passes and graph tail in `rest`. A remaining loop has no such tail.
    if site.unrolled {
        return Err(Unwritten {
            at,
            reason: &reasons::UNROLLED_RETURN,
        });
    }
    let own: Vec<_> = branches
        .iter()
        .map(|(key, own)| (!matches!(key, Key::Unmatched)).then_some(own.as_slice()))
        .collect();
    let (shared, block) = shared(site, &own, rest, at);
    let rest = block.as_deref().unwrap_or(rest);
    let branches = branches
        .into_iter()
        .map(|(key, statements)| {
            let statements = match key {
                Key::Unmatched => Vec::new(),
                Key::Condition(_) => continue_block(site.program, statements, rest, at),
                _ => continued(site.program, &statements, rest),
            };
            (key, statements)
        })
        .collect();
    went_on(site, (key, form), branches, shared, at)
}

/// [`returned`] of branches that have what follows the selection already.
fn went_on(
    site: &Site,
    (key, form): (&Expr, Form),
    branches: Vec<(Key, Vec<Stmt>)>,
    shared: Option<Shared>,
    at: Location,
) -> Result<Vec<Step>, Unwritten> {
    if site.unrolled {
        return Err(Unwritten {
            at,
            reason: &reasons::UNROLLED_RETURN,
        });
    }
    let branches = branches
        .into_iter()
        .map(|(key, statements)| Pending {
            wiring_only: false,
            key,
            statements,
            value: None,
        })
        .collect();
    let mut builder = Builder::new(site);
    selection(
        &mut builder,
        (key, form),
        branches,
        |_| {
            (
                site.result.map(|result| Output::Returned(result.clone())),
                true,
            )
        },
        at,
    )?;
    if let Some(Step::Selection(selection)) = builder.steps.last_mut() {
        selection.shared = shared;
    }
    Ok(builder.steps)
}

/// `let name = if condition { ... } else { ... }`, or a `var`, over a
/// connection, where a branch returns from the graph in its statements or
/// in its value. CTRL-14: each branch's graph has its statements, the
/// name given the branch's value, and then `rest`, and the graph returns
/// what the selection gives.
fn returned_value(
    site: &Site,
    (condition, local, at): (&Expr, usize, Location),
    branches: [Option<(&[Stmt], Option<&Expr>)>; 2],
    rest: &[Stmt],
) -> Result<Vec<Step>, Unwritten> {
    let mut own = Vec::new();
    for branch in branches {
        let (statements, value) = branch.unwrap_or((&[], None));
        let mut statements = statements.to_vec();
        if !always_returns(site.program, &statements) {
            let Some(value) = value else {
                return Err(Unwritten {
                    at,
                    reason: &reasons::MISSING_VALUE,
                });
            };
            statements.push(Stmt::Declare {
                local,
                value: Some(value.clone()),
            });
        }
        own.push(statements);
    }
    let each: Vec<_> = own.iter().map(|own| Some(own.as_slice())).collect();
    let (shared, block) = shared(site, &each, rest, at);
    let rest = block.as_deref().unwrap_or(rest);
    let written = [true, false]
        .into_iter()
        .zip(own)
        .map(|(key, own)| {
            let statements = continue_block(site.program, own, rest, at);
            (Key::Condition(key), statements)
        })
        .collect();
    went_on(site, (condition, Form::If), written, shared, at)
}

/// An `if` or a `switch` over the connection `key` that stands as a
/// statement and returns from no branch. CTRL-14: "After the `if` the
/// `var` is one connection: the branch's binding while that branch is
/// selected, and the binding it had before for a branch that does not
/// assign it": each branch gives the `var` as it leaves it. CTRL-3: "An
/// outputless if has no synthetic result; an omitted false branch
/// performs no conditional work": branches that assign nothing give
/// nothing.
fn assigned(
    site: &Site,
    (key, form): (&Expr, Form),
    branches: Vec<(Key, Vec<Stmt>)>,
    covered: bool,
    at: Location,
) -> Result<Vec<Step>, Unwritten> {
    let branches = branches
        .into_iter()
        .map(|(key, statements)| Pending {
            wiring_only: covered && matches!(key, Key::Default),
            key,
            statements,
            value: None,
        })
        .collect();
    let mut builder = Builder::new(site);
    selection(&mut builder, (key, form), branches, |_| (None, false), at)?;
    Ok(builder.steps)
}

/// CTRL-11, CTRL-14: a first binding can cross a child boundary only
/// when it exists on every path that reaches that boundary.
fn binds_on_exit(var: usize, statements: &[Stmt], tail: Option<&Expr>) -> bool {
    use hgl_analyser::hir::{BinaryOperator, Node};
    let mut bound = false;
    walk_block_nodes_if(statements, tail, &mut |node| {
        if bound {
            return false;
        }
        let binds = |expr: &Expr| binds_on_exit(var, &[], Some(expr));
        bound = match node {
            Node::Statement(Stmt::Assign { local, .. }) if *local == var => true,
            Node::Expression(Expr {
                kind:
                    ExprKind::If {
                        condition,
                        then,
                        otherwise,
                        ..
                    },
                ..
            }) => binds(condition) || (otherwise.as_deref().is_some_and(binds) && binds(then)),
            // EXPR-6: connected Boolean operators are calls in the HIR.
            // A scalar connective can skip its right operand.
            Node::Expression(Expr {
                kind:
                    ExprKind::Binary {
                        operator: op @ (BinaryOperator::And | BinaryOperator::Or),
                        left,
                        right,
                        ..
                    },
                ..
            }) => binds(left) || (crate::graphs::always_evaluates_right(*op, left) && binds(right)),
            Node::Statement(Stmt::Switch {
                selector,
                cases,
                default,
                covered,
                ..
            }) => {
                // An unmatched selector fails and cannot reach the exit (CTRL-6).
                let mut arms = cases
                    .iter()
                    .map(|case| case.body.as_slice())
                    .chain(default.as_deref().filter(|_| !*covered))
                    .peekable();
                binds(selector)
                    || (arms.peek().is_some() && arms.all(|arm| binds_on_exit(var, arm, None)))
            }
            // A loop can make no pass.
            Node::Statement(Stmt::For { sequence, .. }) => binds(sequence),
            Node::Expression(Expr {
                kind: ExprKind::ListComprehension { sequence, .. },
                ..
            }) => binds(sequence),
            Node::Statement(Stmt::While { condition, .. }) => condition.as_ref().is_some_and(binds),
            _ => return true,
        };
        false
    });
    bound
}

/// CTRL-10, EXPR-17: the tail sees declarations and definite assignments
/// of this pass, including first bindings on both arms of a selection.
pub(crate) fn bind_statement(program: &Program, bound: &mut Vec<usize>, statement: &Stmt) {
    // UNIT-12, CTRL-15: ordinary cases bind in the enclosing block,
    // including nested cases. A temporal switch has separate child graphs.
    match statement {
        Stmt::Switch {
            selector,
            cases,
            default,
            covered,
            ..
        } if !selector.is_connection() => {
            let arms = cases
                .iter()
                .map(|case| case.body.as_slice())
                .chain(default.as_deref().filter(|_| !*covered));
            return bind_arms(program, bound, selector, arms);
        }
        // CTRL-11: a missing `else` reaches the end with the bindings before.
        Stmt::Expr(Expr {
            kind:
                ExprKind::If {
                    condition,
                    then,
                    otherwise,
                    ..
                },
            ..
        }) if !condition.is_connection() => {
            let arms = [
                alternative_statements(Some(then)),
                alternative_statements(otherwise.as_deref()),
            ];
            return bind_arms(program, bound, condition, arms.iter().map(Vec::as_slice));
        }
        // CTRL-10: a block's statements run in the graph around it.
        Stmt::Expr(
            block @ Expr {
                kind: ExprKind::Block { .. },
                ..
            },
        ) => {
            for statement in &alternative_statements(Some(block)) {
                bind_statement(program, bound, statement);
            }
            return;
        }
        _ => {}
    }
    if let Stmt::Declare {
        local,
        value: Some(_),
    }
    | Stmt::Inject { local, .. } = statement
    {
        bound.push(*local);
    }
    let one = std::slice::from_ref(statement);
    for var in assigned_outside(one, None) {
        if !bound.contains(&var) && binds_on_exit(var, one, None) {
            bound.push(var);
        }
    }
}

/// CTRL-6, CTRL-11: after one of `arms` is composed for the ordinary value
/// `on`, a local is bound if every arm that reaches its end binds it. An
/// unmatched selector without a default fails.
fn bind_arms<'s>(
    program: &Program,
    bound: &mut Vec<usize>,
    on: &Expr,
    arms: impl Iterator<Item = &'s [Stmt]>,
) {
    let mut entry = Cow::Borrowed(bound.as_slice());
    bind_expression(&mut entry, on);
    let exits = arms.filter(|arm| !always_returns(program, arm)).map(|arm| {
        let mut bound = entry.to_vec();
        for statement in arm {
            bind_statement(program, &mut bound, statement);
        }
        bound
    });
    if let Some(common) = exits.reduce(|mut common, arm| {
        common.retain(|local| arm.contains(local));
        common
    }) {
        *bound = common;
    }
}

/// EXPR-2, CTRL-14: a later argument or child sees only first bindings
/// made on every path. Even a conditional write requires sequencing.
pub(crate) fn bind_expression(bound: &mut Cow<'_, [usize]>, value: &Expr) -> bool {
    let assigned = assigned_outside(&[], Some(value));
    for &var in &assigned {
        if !bound.contains(&var) && binds_on_exit(var, &[], Some(value)) {
            // Clone the site's slice only when the expression adds a binding.
            bound.to_mut().push(var);
        }
    }
    !assigned.is_empty()
}

/// Pushes the selection over the connection `key` of `branches`, giving
/// the consumed value and escaping connections, or the enclosing return, and
/// gives the name of its step. `gives` is asked, with that name, for the
/// result, and whether the statements after it are each branch's own
/// (CTRL-5): its writes then stay in the branch, which gives only the
/// result, the graph's return where it has one.
///
/// CTRL-7: "Captured temporal connections are bound whole and add no
/// membership": each branch takes every connection any branch reads that
/// has a value here (`graphs::taken`), in the order of the locals. Each
/// ordinary value a branch reads is its configuration.
fn selection(
    builder: &mut Builder,
    (key, form): (&Expr, Form),
    branches: Vec<Pending>,
    gives: impl FnOnce(Temp) -> (Option<Output>, bool),
    at: Location,
) -> Result<Temp, Unwritten> {
    let key_from = builder.key(key);
    let name = builder.next();
    let (result, continues) = gives(name);
    let site = &builder.here();
    let (program, locals) = (site.program, site.locals);
    // CTRL-14: a branch of a graph with a result returns on every path.
    let returns = matches!(result, Some(Output::Returned(_)));
    let mut gives: Vec<Output> = result.into_iter().collect();
    let mut read = Vec::new();
    let mut declared = Vec::new();
    let mut assigned = Vec::new();
    let mut branch_writes = Vec::with_capacity(branches.len());
    let mut fields = Vec::new();
    for branch in &branches {
        let mut visit = |node| {
            captured_field(node, &mut fields);
            named_in(node, &mut read, &mut declared);
        };
        walk_statement_nodes(&branch.statements, &mut visit);
        if let Some(value) = &branch.value {
            value.walk_nodes(&mut visit);
        }
        if !continues && !branch.wiring_only {
            assigned.extend(escaping_writes(&branch.statements, branch.value.as_ref()));
        }
        branch_writes.push(assigned_outside(&branch.statements, branch.value.as_ref()));
    }
    // CTRL-4, CTRL-13, CTRL-14: the expression precedes the final bindings,
    // in local order. Every arm forwards the bindings it leaves alone.
    assigned.sort_unstable();
    assigned.dedup();
    // EXPR-2: the key runs before the children capture their inputs.
    let mut bound = Cow::Borrowed(site.bound);
    let key_assigns = bind_expression(&mut bound, key);
    for var in assigned {
        if !(site.is_connection)(var) {
            return Err(Unwritten {
                at,
                reason: &reasons::ORDINARY_VAR,
            });
        }
        if bound.contains(&var)
            || branches.iter().all(|branch| {
                branch.wiring_only
                    || matches!(branch.key, Key::Unmatched)
                    || binds_on_exit(var, &branch.statements, branch.value.as_ref())
            })
        {
            read.push(var);
            gives.push(Output::Var(var));
        }
    }
    if returns
        && branches.iter().any(|branch| {
            !matches!(branch.key, Key::Unmatched) && !always_returns(program, &branch.statements)
        })
    {
        return Err(Unwritten {
            at,
            reason: &reasons::OPEN_RETURN,
        });
    }
    let inputs = taken(locals, &bound, read.clone(), &declared);
    fields.retain(|field| inputs.contains(&field.capture));
    fields.sort_by_key(|field| (field.capture, field.error));
    let mut configured = configured(locals, site.is_connection, &read, &declared, &bound);
    // The run's store is no configuration: each child names the one store
    // itself, and its calls on it are evaluated in wiring (FN-9).
    let store_type = program.capability_type("global_state");
    let stores: Vec<_> = configured
        .iter()
        .copied()
        .filter(|&local| store_type.as_ref() == Some(&locals[local].ty))
        .collect();
    configured.retain(|local| !stores.contains(local));
    // Rc shares one immutable boundary across all the child graphs.
    let captures = Rc::new(Captures {
        inputs,
        configured,
        stores,
    });
    // What every child has a value for as it starts, the stores among it (FN-9).
    let given = [
        captures.inputs.as_slice(),
        &captures.configured,
        &captures.stores,
    ]
    .concat();
    note_all(Work::BoundInput, given.len());
    let branches = branches
        .into_iter()
        .zip(branch_writes)
        .map(|(branch, writes)| {
            // Even a first binding confined to this arm needs local storage.
            let mut declares: Vec<_> = writes
                .iter()
                .copied()
                .filter(|var| !bound.contains(var))
                .collect();
            // The continuation owns its ordinary variables and can rebind
            // them between passes, including through a var parameter.
            if continues {
                declares.extend(
                    captures
                        .configured
                        .iter()
                        .copied()
                        .filter(|&var| locals[var].kind == hgl_analyser::LocalKind::Var),
                );
            }
            let (body, sources) = child(site, &given, &branch, &gives, at);
            Branch {
                key: branch.key,
                discarded: (branch.wiring_only && may_return(&branch.statements)).then(|| {
                    DiscardedReturn {
                        result: site.result.cloned(),
                    }
                }),
                declares,
                sources,
                body: Graph {
                    captures: Rc::clone(&captures),
                    body,
                    gives: gives.clone(),
                    holds_sink: false,
                    holds_sink_in: Vec::new(),
                },
            }
        })
        .collect();
    builder.steps.push(Step::Selection(Selection {
        form,
        key: key_from,
        key_ty: key.ty.clone(),
        key_at: key.at,
        key_assigns,
        at,
        captures,
        fields,
        gives,
        shared: None,
        branches,
    }));
    Ok(name)
}

/// The statements of `branch`, a graph of its own in which only what it
/// takes, `bound`, has a value (CTRL-7), and the sources of what it `gives`,
/// taken in a last statement (CTRL-3, CTRL-4).
fn child(
    site: &Site,
    bound: &[LocalId],
    branch: &Pending,
    gives: &[Output],
    at: Location,
) -> (Vec<Statement>, Vec<Operand>) {
    if matches!(branch.key, Key::Unmatched) {
        return (Vec::new(), Vec::new());
    }
    let site = Site {
        bound,
        hoisted: &[],
        // CTRL-6, FN-3: even a child with no outputs can wire a nested
        // default that returns from the enclosing function.
        ..*site
    };
    let (mut body, bound) =
        statement::run_with_tail(&site, &branch.statements, branch.value.as_ref(), false);
    let refused = gives
        .iter()
        .any(|output| !matches!(output, Output::Returned(_)))
        && statement::result_after_case_refusal(&mut body);
    let site = Site {
        bound: &bound,
        ..site
    };
    let mut last = Builder::new(&site);
    let mut sources = Vec::new();
    // A lone value is taken where it is written.
    let mut taken_at = at;
    for output in gives {
        let ty = output.ty(site.locals);
        sources.push(match (output, &branch.value) {
            (Output::Returned(_), _) => continue,
            _ if refused || branch.wiring_only => last.silent(at, ty),
            (Output::Var(local), _) => Operand::Local { local: *local },
            (Output::Value { .. }, Some(value)) => {
                if gives.len() == 1 {
                    taken_at = value.at;
                }
                last.taken(value, ty)
            }
            (Output::Value { .. }, None) => last.silent(at, ty),
        });
    }
    if !sources.is_empty() {
        body.push(Statement {
            at: taken_at,
            steps: last.steps,
            ends: false,
            discarded_call: false,
        });
    }
    (body, sources)
}
