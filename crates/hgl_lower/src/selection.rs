//! A graph's `if` and `switch` over a connection, as a selection: one
//! child graph for each branch, of which the one the key selects runs
//! (CTRL-2, CTRL-3, CTRL-5, CTRL-6, CTRL-13 to CTRL-15). Part of
//! lowering: it reads the analysed program and says, with no target's
//! words, what each selection is; a transpiler prints it.
//!
//! ```text
//! graph statement --[statement]--> Lowered::Step --> (target prints)
//! `if` value      --[value]------> Selection          --> (target prints)
//! ```
//!
//! A [`Selection`] names its key, what each branch's child takes of the
//! graph around it (the connections whole and the ordinary values as its
//! configuration, CTRL-7), what each child composes, what the graph does
//! with what the selection gives, and where a child composes an ordinary
//! value that may fail (ERR-5, FN-9). What a target cannot write of it,
//! a capability a child reads, say, is the target's to report.

use std::borrow::Cow;
use std::rc::Rc;

use crate::{
    instances::Instances,
    reasons::{self, Reason},
    wire::{KeyedMap, Reduction, Temp, Wire, readers::Readers},
};
use hgl_analyser::hir::{Case, Expr, ExprKind, IfInference, Local, Stmt};
use hgl_analyser::hir::{ValueCategory, walk_statement_nodes};
use hgl_analyser::{Program, Type};
use hgl_diagnostics::Location;

use crate::graphs::{
    alternative_statements, always_returns, argument_at, argument_return, assigned_outside,
    composes_store, computed_while_built, configured, continued, may_return, named_in,
    nested_return, parts, returning, returning_temporal_if, taken, temporal_return, with_argument,
};

/// Where a selection is written: what lowering needs of the graph
/// around it.
pub struct Site<'a> {
    /// The analysed program.
    pub program: &'a Program,
    /// Lowered specializations reached while building a child (FN-17).
    pub instances: &'a Instances,
    /// The locals of the graph's body.
    pub locals: &'a [Local],
    /// The locals that have a value where the selection stands: what a
    /// child may take of the graph (`graphs::taken`).
    pub bound: &'a [usize],
    /// For each local, whether it holds a connection there (CTRL-14: "A
    /// `var` keeps the category of its first value").
    pub is_connection: &'a dyn Fn(usize) -> bool,
    /// ERR-12, ERR-15: the contextual reads available at a consuming node.
    pub readers: &'a Readers,
    /// Whether a composition loop still encloses this selection after pass expansion.
    pub unrolled: bool,
    /// The result of the graph, which a `return` gives.
    pub result: Option<&'a Type>,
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
    /// A `case` label of a `switch`, a typed source constant (CTRL-6).
    Label(Box<Expr>),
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

/// What happens when this graph is built (FN-9, ERR-5). The operations
/// themselves stay in source order among its steps.
#[derive(Debug, Clone)]
pub struct Built {
    /// Building the graph reads a captured store or reaches a store injection.
    pub live_store: bool,
    /// Where ordinary work can fail during composition, including called graphs.
    pub fallible: Option<Location>,
}

impl Built {
    /// FN-9, ERR-5: whether composition must wait until this child is selected.
    pub fn on_activation(&self) -> bool {
        self.live_store || self.fallible.is_some()
    }
}

/// The common boundary of the children of a selection (CTRL-7).
#[derive(Debug, Clone)]
pub struct Captures {
    /// Connections bound whole at the graph boundary (CTRL-7).
    pub inputs: Vec<usize>,
    /// Ordinary configuration in local order, excluding the live store.
    pub configured: Vec<usize>,
    /// All outer names of the run store to bind when this child activates (CAP-6).
    pub stores: Vec<usize>,
}

/// Ordered graph wiring and what it gives to its enclosing graph.
#[derive(Debug, Clone)]
pub struct Graph {
    /// The child boundary, shared by all arms of the same selection.
    pub captures: Rc<Captures>,
    /// Work whose timing matters when building this graph.
    pub built: Built,
    /// Wiring in source order.
    pub steps: Vec<Step>,
    /// Connections the graph gives (CTRL-4).
    pub gives: Vec<Output>,
}

/// A step in a graph. A child body retains its HIR until the walk visits it.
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
    /// A statement for the existing graph walk.
    Hir(Stmt),
}

impl Step {
    /// The single temporary given to a later operand, alongside any
    /// rebindings a selection makes (CTRL-4).
    pub fn temp(&self) -> Option<Temp> {
        let outputs = match self {
            Self::Wire(wire) => wire.gives.as_slice(),
            Self::KeyedMap(map) => std::slice::from_ref(&map.gives),
            Self::Reduction(reduction) => std::slice::from_ref(&reduction.gives),
            Self::Selection(selection) => &selection.gives,
            Self::Each(each) => std::slice::from_ref(&each.entry.as_ref()?.gives),
            Self::Hir(_) => return None,
        };
        outputs.iter().find_map(|output| match output {
            Output::Value { name, .. } => Some(*name),
            _ => None,
        })
    }
}

/// A runtime selection over a connection (CTRL-2, CTRL-15). Its branches
/// share a boundary so any one of them can be selected by the same key.
#[derive(Debug, Clone)]
pub struct Selection {
    /// The HGL construct this step implements.
    pub form: Form,
    /// The connection selecting a child.
    pub key: Expr,
    /// Evaluating the key assigns an outer binding before the child captures it.
    pub key_assigns: bool,
    /// The source location of the selection.
    pub at: Location,
    /// Connections, configuration and store aliases shared by its children.
    pub captures: Rc<Captures>,
    /// Connections the selection gives the enclosing graph.
    pub gives: Vec<Output>,
    /// Child graphs in source order, including a fallback for a switch.
    pub branches: Vec<Branch>,
}

/// A child graph and the key that starts it.
#[derive(Debug, Clone)]
pub struct Branch {
    /// What selects the branch.
    pub key: Key,
    /// The complete child graph.
    pub body: Graph,
    /// Outer variables needing storage inside the child: first bindings, and
    /// ordinary variables carried by value into a returning continuation (CTRL-5).
    pub declares: Vec<usize>,
    /// Sources for the ordered outputs after the steps. A missing expression
    /// supplies a silent connection (CTRL-3). Returning and unmatched arms
    /// terminate in their steps or failure and have no sources here.
    pub sources: Vec<Option<Expr>>,
}

/// A form lowering does not express yet, and where.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Unwritten {
    /// Where it is.
    pub at: Location,
    /// What it is, as a noun phrase.
    pub reason: &'static Reason,
}

/// What a statement of a graph is to this module.
#[derive(Debug, Clone)]
pub enum Lowered {
    /// An ordinary statement handled by the existing walk.
    No,
    /// A graph step. `ends` is true where the statements after it are in
    /// its branches and are not written again.
    Step {
        /// The lowered graph step.
        step: Step,
        /// Whether the statements after it are its.
        ends: bool,
    },
    /// A block or wiring-time alternative containing a returning selection,
    /// rewritten with its continuation. It consumes the rest of the run (CTRL-5).
    Continued(Stmt),
    /// A form lowering does not express yet. `ends` as for
    /// [`Lowered::Step`].
    Unwritten {
        /// What and where.
        unwritten: Unwritten,
        /// Whether the statements after it are its.
        ends: bool,
    },
}

/// One branch while it is lowered: what selects it, its statements, and
/// what it gives after them.
struct Pending {
    key: Key,
    statements: Vec<Stmt>,
    value: Option<Expr>,
}

/// What `statement`, a statement of a graph followed by `rest`, is: a
/// selection, a composition loop, a form containing a return, or a HIR fallback.
pub fn statement(site: &Site, statement: &Stmt, rest: &[Stmt]) -> Lowered {
    match statement {
        Stmt::For {
            names,
            sequence,
            body,
            at,
        } => match crate::each::lower(names, sequence, body, *at) {
            Ok(each) => Lowered::Step {
                step: each.map_or_else(|| Step::Hir(statement.clone()), Step::Each),
                ends: false,
            },
            Err(unwritten) => Lowered::Unwritten {
                unwritten,
                ends: false,
            },
        },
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
                return ended(returned(site, (condition, Form::If), branches, rest, *at));
            }
            written(assigned(site, (condition, Form::If), branches, *at))
        }
        // CTRL-15: "over a connection each case is a child graph selected
        // at runtime".
        Stmt::Switch {
            selector,
            cases,
            default,
            at,
        } if selector.is_connection() => {
            let mut branches: Vec<(Key, Vec<Stmt>)> = cases
                .iter()
                .map(|case| (Key::Label(Box::new(case.label.clone())), case.body.clone()))
                .collect();
            match default {
                Some(default) => branches.push((Key::Default, default.clone())),
                // CTRL-6: "An unmatched selector uses default or fails".
                None => branches.push((Key::Unmatched, Vec::new())),
            }
            if branches
                .iter()
                .any(|(_, statements)| may_return(statements))
            {
                return ended(returned(
                    site,
                    (selector, Form::Switch),
                    branches,
                    rest,
                    *at,
                ));
            }
            // UNIT-12: "A `switch` case has no scope of its own: its
            // statements bind in the block around the `switch`". A case
            // here is a graph of its own, so a binding of one that is read
            // after the `switch` is not expressed yet.
            let outlives = branches
                .iter()
                .flat_map(|(_, statements)| statements)
                .filter_map(|bound| match bound {
                    Stmt::Declare { local, .. } => Some(*local),
                    _ => None,
                })
                .any(|local| reads(rest, local));
            if outlives {
                return ended(Err(Unwritten {
                    at: *at,
                    reason: &reasons::CASE_BINDING,
                }));
            }
            written(assigned(site, (selector, Form::Switch), branches, *at))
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
        } if returning_temporal_if(value) => ended(returned_value(
            site,
            (condition, *local, *at),
            [Some(parts(then)), otherwise.as_deref().map(parts)],
            rest,
        )),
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
            Lowered::Continued(statement_block(statements, block.at))
        }
        // An `if` over an ordinary value that stands as a statement, with
        // a returning `if` or `switch` in a branch: what follows it is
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
            && (nested_return(&alternative_statements(Some(then)))
                || nested_return(&alternative_statements(otherwise.as_deref()))) =>
        {
            let block = |statements: Vec<Stmt>| {
                Box::new(Expr {
                    kind: ExprKind::Block {
                        statements,
                        value: None,
                    },
                    ty: whole.ty.clone(),
                    at: whole.at,
                    category: ValueCategory::Value,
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
            Lowered::Continued(Stmt::Expr(Expr {
                kind: ExprKind::If {
                    condition: condition.clone(),
                    then: block(then),
                    otherwise: Some(block(other)),
                    inference: IfInference::None,
                },
                ..whole.clone()
            }))
        }
        // The same of a `switch` over an ordinary value (CTRL-15: it
        // "composes the one case selected").
        Stmt::Switch {
            selector,
            cases,
            default,
            at,
        } if !rest.is_empty()
            && (cases.iter().any(|case| nested_return(&case.body))
                || default.as_deref().is_some_and(nested_return)) =>
        {
            Lowered::Continued(Stmt::Switch {
                selector: selector.clone(),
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
                    .map(|statements| continued(site.program, statements, rest)),
                at: *at,
            })
        }
        _ => match argument_arms(site.program, statement) {
            // CTRL-5, CTRL-14: a returning `if` given as an argument
            // stands as a statement, each branch followed by the statement
            // with that branch's value in its place, and then by `rest`.
            Some((condition, arms)) => {
                let at = condition.at;
                let block = |statements: Vec<Stmt>| {
                    Box::new(Expr {
                        kind: ExprKind::Block {
                            statements,
                            value: None,
                        },
                        ty: Type::Unknown,
                        category: ValueCategory::Value,
                        at,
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
                });
                Lowered::Continued(statement_block(vec![selected], at))
            }
            None => Lowered::No,
        },
    }
}

/// CTRL-5, EXPR-2: for a statement with a returning `if` over a
/// connection as an argument (see [`argument_return`]), its condition and
/// the statements of each branch. A branch that returns on every path is
/// its statements. Another is the statement with the branch in place of
/// the `if`: its value alone, or the whole branch where it has statements.
/// `None` where a branch that goes on can also return, or the `if` has no
/// `else`; those stay refused where the `if` is lowered as a value.
fn argument_arms<'s>(program: &Program, statement: &'s Stmt) -> Option<(&'s Expr, [Vec<Stmt>; 2])> {
    let path = argument_return(statement)?;
    let ExprKind::If {
        condition,
        then,
        otherwise: Some(otherwise),
        ..
    } = &argument_at(statement, &path)?.kind
    else {
        return None;
    };
    let arm = |branch: &Expr| {
        let (statements, value) = parts(branch);
        if always_returns(program, statements) {
            return Some(statements.to_vec());
        }
        if may_return(statements) || returning(value) {
            return None;
        }
        value?;
        let by = match statements.is_empty() {
            true => value?.clone(),
            false => branch.clone(),
        };
        Some(vec![with_argument(statement, &path, by)])
    };
    Some((condition, [arm(then)?, arm(otherwise)?]))
}

/// CTRL-5, CTRL-14: the statement lists into each of which [`statement`]
/// writes what follows `statement`, where they reach their end; `None`
/// where what follows is written once, after it. This follows the cases
/// of [`statement`] in its order, so that pass expansion can count the
/// copies a continuation makes before it is written (#1503). `passes` names
/// a loop that stands for passes it was not expanded into, where those
/// passes would return.
pub(crate) fn continuation_arms(
    program: &Program,
    statement: &Stmt,
    passes: &dyn Fn(&Stmt) -> bool,
) -> Option<Vec<Vec<Stmt>>> {
    // A loop left to stand for returning passes puts their returning
    // selections directly in the arm, as `nested_return` sees them once expanded.
    let nested = |arm: &Vec<Stmt>| nested_return(arm) || arm.iter().any(passes);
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
            ..
        } => {
            // CTRL-6: with no `default`, an unmatched selector fails and
            // continues nowhere.
            let arms: Vec<_> = cases
                .iter()
                .map(|case| case.body.clone())
                .chain(default.iter().cloned())
                .collect();
            let takes = match selector.is_connection() {
                true => arms.iter().any(|arm| may_return(arm)),
                false => arms.iter().any(nested),
            };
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
        _ => argument_arms(program, statement).map(|(_, arms)| arms.to_vec()),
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

/// A statement block whose statements produce no trailing value (UNIT-12).
fn statement_block(statements: Vec<Stmt>, at: Location) -> Stmt {
    Stmt::Expr(Expr {
        kind: ExprKind::Block {
            statements,
            value: None,
        },
        ty: Type::Unknown,
        category: ValueCategory::Value,
        at,
    })
}

/// The `if` `value` over a connection, whose value is used (CTRL-13):
/// "It is a connection when its condition is one ... With no `else`,
/// under a temporal condition it is a connection of `T` that never ticks
/// while the condition is false (CTRL-3)". `None` where `value` is no
/// `if` over a connection.
pub fn value(site: &Site, value: &Expr) -> Option<Result<Selection, Unwritten>> {
    named_value(site, site.bound, value, Temp(0))
}

/// A selection within an expression run takes its name and current bindings
/// from that run. Earlier arguments may already have bound locals (EXPR-2).
pub(crate) fn named_value(
    site: &Site,
    bound: &[usize],
    value: &Expr,
    name: Temp,
) -> Option<Result<Selection, Unwritten>> {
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
            key: Key::Condition(true),
            statements: then_statements.to_vec(),
            value: then_value.cloned(),
        },
        Pending {
            key: Key::Condition(false),
            statements: other.map_or(Vec::new(), |(statements, _)| statements.to_vec()),
            value: other.and_then(|(_, value)| value.cloned()),
        },
    ];
    Some(selection(
        site,
        bound,
        (condition, Form::If),
        branches,
        Some(Output::Value {
            name,
            ty: value.ty.clone(),
        }),
        value.at,
    ))
}

/// A selection whose statements after it are its own.
fn ended(lowered: Result<Selection, Unwritten>) -> Lowered {
    match lowered {
        Ok(selection) => Lowered::Step {
            step: Step::Selection(selection),
            ends: true,
        },
        Err(unwritten) => Lowered::Unwritten {
            unwritten,
            ends: true,
        },
    }
}

/// A selection after which the run goes on.
fn written(lowered: Result<Selection, Unwritten>) -> Lowered {
    match lowered {
        Ok(selection) => Lowered::Step {
            step: Step::Selection(selection),
            ends: false,
        },
        Err(unwritten) => Lowered::Unwritten {
            unwritten,
            ends: false,
        },
    }
}

/// True where `statements` read or assign `local`, at any depth.
fn reads(statements: &[Stmt], local: usize) -> bool {
    let mut found = false;
    walk_statement_nodes(statements, &mut |node| {
        let (mut read, mut declared) = (Vec::new(), Vec::new());
        named_in(node, &mut read, &mut declared);
        found |= read.contains(&local);
    });
    found
}

/// An `if` or a `switch` over the connection `key` that stands as a
/// statement and has a `return` in a branch. CTRL-14: "A `return value`
/// in a branch of a temporal `if` makes the graph's result that value
/// while the branch is selected and the continuation's otherwise": each
/// branch is its statements and then `rest`, where it reaches them, and
/// the graph returns what the selection gives.
fn returned(
    site: &Site,
    (key, form): (&Expr, Form),
    branches: Vec<(Key, Vec<Stmt>)>,
    rest: &[Stmt],
    at: Location,
) -> Result<Selection, Unwritten> {
    // CTRL-5: fixed positions and resolved ranges have already exposed their
    // later passes and graph tail in `rest`. A remaining loop has no such tail.
    if site.unrolled {
        return Err(Unwritten {
            at,
            reason: &reasons::UNROLLED_RETURN,
        });
    }
    let Some(result) = site.result else {
        return Err(Unwritten {
            at,
            reason: &reasons::NO_RESULT,
        });
    };
    let branches = branches
        .into_iter()
        .map(|(key, statements)| Pending {
            statements: match key {
                Key::Unmatched => Vec::new(),
                Key::Condition(_) => continue_block(site.program, statements, rest, at),
                _ => continued(site.program, &statements, rest),
            },
            key,
            value: None,
        })
        .collect();
    selection(
        site,
        site.bound,
        (key, form),
        branches,
        Some(Output::Returned(result.clone())),
        at,
    )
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
) -> Result<Selection, Unwritten> {
    let mut written = Vec::new();
    for (key, branch) in [true, false].into_iter().zip(branches) {
        let (statements, value) = branch.unwrap_or((&[], None));
        let statements = match value {
            _ if always_returns(site.program, statements) => statements.to_vec(),
            Some(value) => {
                let mut all = statements.to_vec();
                all.push(Stmt::Declare {
                    local,
                    value: Some(value.clone()),
                });
                continue_block(site.program, all, rest, at)
            }
            None => {
                return Err(Unwritten {
                    at,
                    reason: &reasons::MISSING_VALUE,
                });
            }
        };
        written.push((Key::Condition(key), statements));
    }
    returned(site, (condition, Form::If), written, &[], at)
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
    at: Location,
) -> Result<Selection, Unwritten> {
    let branches = branches
        .into_iter()
        .map(|(key, statements)| Pending {
            key,
            statements,
            value: None,
        })
        .collect();
    selection(site, site.bound, (key, form), branches, None, at)
}

/// CTRL-11, CTRL-14: a first binding can cross a child boundary only
/// when it exists on every path that reaches that boundary.
fn binds_on_exit(var: usize, statements: &[Stmt], tail: Option<&Expr>) -> bool {
    use hgl_analyser::hir::{BinaryOperator, Node, walk_block_nodes_if};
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
                ..
            }) => {
                // An unmatched selector fails and cannot reach the exit (CTRL-6).
                binds(selector)
                    || ((!cases.is_empty() || default.is_some())
                        && cases
                            .iter()
                            .all(|case| binds_on_exit(var, &case.body, None))
                        && default
                            .as_ref()
                            .is_none_or(|body| binds_on_exit(var, body, None)))
            }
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
    if let Stmt::Switch {
        selector,
        cases,
        default,
        ..
    } = statement
        && !selector.is_connection()
    {
        let mut entry = Cow::Borrowed(bound.as_slice());
        bind_expression(&mut entry, selector);
        // CTRL-6, CTRL-11: only paths reaching the tail participate.
        // An unmatched selector without a default fails.
        let exits = cases
            .iter()
            .map(|case| case.body.as_slice())
            .chain(default.as_deref())
            .filter(|body| !always_returns(program, body))
            .map(|body| {
                let mut arm = entry.to_vec();
                for statement in body {
                    bind_statement(program, &mut arm, statement);
                }
                arm
            });
        if let Some(common) = exits.reduce(|mut common, arm| {
            common.retain(|local| arm.contains(local));
            common
        }) {
            *bound = common;
        }
        return;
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

/// The selection over the connection `key` of `branches`, giving
/// the consumed value and escaping connections, or the enclosing return.
///
/// CTRL-7: "Captured temporal connections are bound whole and add no
/// membership": each branch takes every connection any branch reads that
/// has a value here (`graphs::taken`), in the order of the locals. Each
/// ordinary value a branch reads is its configuration.
fn selection(
    site: &Site,
    entry: &[usize],
    (key, form): (&Expr, Form),
    branches: Vec<Pending>,
    result: Option<Output>,
    at: Location,
) -> Result<Selection, Unwritten> {
    let (program, locals) = (site.program, site.locals);
    let returns = matches!(result, Some(Output::Returned(_)));
    let mut gives: Vec<Output> = result.into_iter().collect();
    let mut read = Vec::new();
    let mut declared = Vec::new();
    let mut assigned = Vec::new();
    let mut branch_writes = Vec::with_capacity(branches.len());
    for branch in &branches {
        let mut visit = |node| named_in(node, &mut read, &mut declared);
        walk_statement_nodes(&branch.statements, &mut visit);
        if let Some(value) = &branch.value {
            value.walk_nodes(&mut visit);
        }
        let writes = assigned_outside(&branch.statements, branch.value.as_ref());
        if !returns {
            assigned.extend_from_slice(&writes);
        }
        branch_writes.push(writes);
    }
    // CTRL-4, CTRL-13, CTRL-14: the expression precedes the final bindings,
    // in local order. Every arm forwards the bindings it leaves alone.
    assigned.sort_unstable();
    assigned.dedup();
    // EXPR-2: the key runs before the children capture their inputs.
    let mut bound = Cow::Borrowed(entry);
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
                matches!(branch.key, Key::Unmatched)
                    || binds_on_exit(var, &branch.statements, branch.value.as_ref())
            })
        {
            read.push(var);
            gives.push(Output::Var(var));
        }
    }
    let inputs = taken(locals, &bound, &[], read.clone(), &declared);
    let mut configured = configured(locals, site.is_connection, &read, &declared, &bound);
    // The run's store is no configuration: the statements that operate on
    // it run as the child starts (FN-9).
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
    let branches = branches
        .into_iter()
        .zip(branch_writes)
        .map(|(branch, writes)| {
            let body = branch.statements;
            let tails: Vec<_> = branch.value.iter().collect();
            let mut read = Vec::new();
            let mut declared = Vec::new();
            if !captures.stores.is_empty() {
                let mut visit = |node| named_in(node, &mut read, &mut declared);
                walk_statement_nodes(&body, &mut visit);
                for tail in &tails {
                    tail.walk_nodes(&mut visit);
                }
            }
            let live_store = captures.stores.iter().any(|local| read.contains(local))
                || composes_store(program, site.instances, locals, &body, &tails);
            let built = Built {
                live_store,
                fallible: computed_while_built(program, site.instances, &body, &tails),
            };
            if returns && !matches!(branch.key, Key::Unmatched) && !always_returns(program, &body) {
                return Err(Unwritten {
                    at,
                    reason: &reasons::OPEN_RETURN,
                });
            }
            // Even a first binding confined to this arm needs local storage.
            let mut declares: Vec<_> = writes
                .into_iter()
                .filter(|var| !bound.contains(var))
                .collect();
            // The continuation owns its ordinary variables and can rebind
            // them between passes, including through a var parameter.
            if returns {
                declares.extend(
                    captures
                        .configured
                        .iter()
                        .copied()
                        .filter(|&var| locals[var].kind == hgl_analyser::LocalKind::Var),
                );
            }
            let mut sources = Vec::new();
            if !matches!(branch.key, Key::Unmatched) {
                for output in &gives {
                    match output {
                        Output::Value { .. } => sources.push(branch.value.clone()),
                        Output::Var(var) => {
                            sources.push(Some(Expr {
                                kind: ExprKind::Local(*var),
                                ty: locals[*var].ty.clone(),
                                at,
                                category: locals[*var].category,
                            }));
                        }
                        Output::Returned(_) => {}
                    }
                }
            }
            Ok(Branch {
                key: branch.key,
                declares,
                sources,
                body: Graph {
                    captures: Rc::clone(&captures),
                    built,
                    steps: body.into_iter().map(Step::Hir).collect(),
                    gives: gives.clone(),
                },
            })
        })
        .collect::<Result<_, _>>()?;
    Ok(Selection {
        form,
        key: key.clone(),
        key_assigns,
        at,
        captures,
        gives,
        branches,
    })
}
