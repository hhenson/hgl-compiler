//! What is composed in place where a graph is built: one arm of an `if` or
//! a `switch` over an ordinary value (CTRL-1, CTRL-11, CTRL-15), and a
//! block (CTRL-10). Part of lowering, beside `selection`, whose branches
//! are graphs of their own.
//!
//! ```text
//! ordinary `if`, `switch`, block --[statement]--> Choice, Block --> (target prints)
//! the same, giving a connection --[Builder]----> Choice, Block in a run
//! ```
//!
//! An arm and a block share the graph's locals: what they hold is lowered
//! here, statement by statement, each with what is bound where it stands.

use std::borrow::Cow;
use std::collections::HashMap;

use hgl_analyser::hir::{Case, Expr, ExprKind, Local, LocalId, Node, Stmt, walk_statement_nodes};
use hgl_diagnostics::Location;

use crate::graphs::{alternative_statements, anonymous_captures, may_return, parts, returning};
use crate::reasons;
use crate::selection::{Form, Key, Output, Site, Step, bind_expression};
use crate::statement::{self, Ordinary, Statement};
use crate::wire::{Builder, Operand, Unwritten};
use crate::work::{Work, note};

/// `if n > 0 { .. } else { .. }`, `switch n { .. }` over an ordinary value
/// (CTRL-1, CTRL-11, CTRL-15).
#[derive(Debug, Clone)]
pub struct Choice {
    /// Where it is.
    pub at: Location,
    /// Which statement it is.
    pub form: Form,
    /// The value, evaluated once, before any arm.
    pub on: Ordinary,
    /// The arms, in source order: the first that matches is composed, and
    /// no other. One is absent where the source has none: an `if` with no
    /// `else`, or a `switch` whose cases name every value (CTRL-6).
    pub arms: Vec<Arm>,
    /// The connection of an `if` whose value is used (CTRL-13).
    pub gives: Option<Output>,
    /// True for an `if` written as the `else if` of the choice around it,
    /// whose arm of `false` holds it alone.
    pub else_if: bool,
    /// The locals a `switch`'s cases bind that are read after it, including
    /// anonymous captures (FN-14). They are declared before it, and a case
    /// that binds one assigns it (UNIT-12).
    pub binds: Vec<LocalId>,
}

/// What is composed for one value of a [`Choice`]. It shares the graph's
/// locals (CTRL-11).
#[derive(Debug, Clone)]
pub struct Arm {
    /// The value it is for.
    pub key: Key,
    /// Its statements.
    pub body: Vec<Statement>,
    /// What it gives, taken in its last statement, already of the type
    /// [`Choice::gives`] has.
    pub gives: Option<Operand>,
}

/// `{ .. }` as a statement, or one that gives a connection (CTRL-10).
#[derive(Debug, Clone)]
pub struct Block {
    /// Where it is.
    pub at: Location,
    /// Its statements.
    pub body: Vec<Statement>,
    /// What it gives, taken in its last statement.
    pub from: Option<Operand>,
    /// The connection it gives.
    pub gives: Option<Output>,
    /// Set where the block is one of several copies of what follows a
    /// selection, to the mark of that selection
    /// ([`Selection::shared`](crate::selection::Selection::shared)). Its
    /// ordinary work is the same in each and is done once (FN-3, CTRL-5).
    pub shared: Option<Location>,
}

/// `statement`, an `if`, a `switch` or a block over ordinary values, as the
/// step it is. `None` for any other.
pub(crate) fn statement(
    site: &Site,
    statement: &Stmt,
    case_reads: Option<&dyn Fn(LocalId) -> bool>,
    in_value: bool,
) -> Option<Step> {
    match statement {
        Stmt::Switch {
            selector,
            cases,
            default,
            covered,
            at,
        } => Some(Step::Choice(switch(
            site,
            (statement, selector, *at),
            (cases, default.as_deref(), *covered),
            case_reads,
            in_value,
        ))),
        Stmt::Expr(
            value @ Expr {
                kind:
                    ExprKind::If {
                        condition,
                        then,
                        otherwise,
                        ..
                    },
                ..
            },
        ) => {
            let on = statement::ordinary(site, condition);
            let bound = bound_after(site, condition);
            let site = Site {
                bound: &bound,
                ..*site
            };
            let arm = |key, statements: &[Stmt]| Arm {
                key: Key::Condition(key),
                body: statement::run(&site, statements, in_value).0,
                gives: None,
            };
            let mut arms = vec![arm(true, &alternative_statements(Some(then)))];
            if let Some(otherwise) = otherwise.as_deref() {
                let mut other = arm(false, &alternative_statements(Some(otherwise)));
                if matches!(otherwise.kind, ExprKind::If { .. })
                    && let [Statement { steps, .. }] = other.body.as_mut_slice()
                    && let [Step::Choice(next)] = steps.as_mut_slice()
                {
                    next.else_if = true;
                }
                arms.push(other);
            }
            Some(Step::Choice(Choice {
                at: value.at,
                form: Form::If,
                on,
                arms,
                gives: None,
                else_if: false,
                binds: Vec::new(),
            }))
        }
        Stmt::Expr(
            block @ Expr {
                kind: ExprKind::Block { .. },
                ..
            },
        ) => Some(Step::Block(Block {
            at: block.at,
            body: statement::run(site, &alternative_statements(Some(block)), in_value).0,
            from: None,
            gives: None,
            shared: crate::selection::shared_block(statement),
        })),
        _ => None,
    }
}

/// CTRL-6, CTRL-15: "over a connection each case is a child graph", and over
/// an ordinary value the graph composes the one case selected.
fn switch(
    site: &Site,
    (statement, selector, at): (&Stmt, &Expr, Location),
    (cases, default, covered): (&[Case], Option<&[Stmt]>, bool),
    case_reads: Option<&dyn Fn(LocalId) -> bool>,
    in_value: bool,
) -> Choice {
    let on = statement::ordinary(site, selector);
    let bound = bound_after(site, selector);
    let binds = outliving(statement, site.statements, site.hoisted);
    let hoisted = [site.hoisted, &binds].concat();
    let site = Site {
        bound: &bound,
        hoisted: &hoisted,
        ..*site
    };
    let arm = |key, statements: &[Stmt]| {
        let statements = hoisted_body(statements, &hoisted, site.locals);
        Arm {
            key,
            body: statement::run_with_case_reads(&site, &statements, case_reads, in_value).0,
            gives: None,
        }
    };
    let mut arms: Vec<_> = cases
        .iter()
        .map(|case| {
            let label = Box::new(case.label.clone());
            arm(Key::Label(label, case.value.clone()), &case.body)
        })
        .collect();
    if !covered {
        // CTRL-6: "An unmatched selector uses default or fails".
        arms.push(match default {
            Some(default) => arm(Key::Default, default),
            None => arm(Key::Unmatched, &[]),
        });
    }
    Choice {
        at,
        form: Form::Switch,
        on,
        arms,
        gives: None,
        else_if: false,
        binds,
    }
}

/// What is bound once the ordinary value `on` is evaluated at `site`.
pub(crate) fn bound_after(site: &Site, on: &Expr) -> Vec<LocalId> {
    let mut bound = site.bound.into();
    bind_expression(&mut bound, on);
    bound.into_owned()
}

impl Builder<'_, '_> {
    /// CTRL-1, CTRL-13: the `if` `value` over the ordinary value `condition`,
    /// whose value is a connection. With no `else`, it never ticks where its
    /// branch is not composed.
    pub(crate) fn chosen(
        &mut self,
        value: &Expr,
        condition: &Expr,
        branches: [Option<&Expr>; 2],
    ) -> Operand {
        let arms = branches.map(|branch| branch.map_or((&[][..], None), parts));
        if arms
            .iter()
            .any(|(statements, value)| may_return(statements) || returning(*value))
        {
            return self.refused(value, Unwritten::new(value.at, &reasons::CHOICE_RETURN));
        }
        let site = self.here();
        let on = statement::ordinary(&site, condition);
        let bound = bound_after(&site, condition);
        let site = Site {
            bound: &bound,
            ..site
        };
        let [then, other] = arms.map(|(statements, given)| gives(&site, value, statements, given));
        let arm = |key, (body, from)| Arm {
            key: Key::Condition(key),
            body,
            gives: Some(from),
        };
        let arms = vec![arm(true, then), arm(false, other)];
        self.composed(
            |gives| {
                Step::Choice(Choice {
                    at: value.at,
                    form: Form::If,
                    on,
                    arms,
                    gives: Some(gives),
                    else_if: false,
                    binds: Vec::new(),
                })
            },
            value,
        )
    }

    /// CTRL-10: a block with statements, whose value is a connection.
    pub(crate) fn block(&mut self, value: &Expr, statements: &[Stmt], tail: &Expr) -> Operand {
        // CTRL-5: only statement lowering has the enclosing continuation.
        if crate::graphs::temporal_return_in_block(statements, Some(tail)) {
            return self.refused(value, Unwritten::new(value.at, &reasons::BLOCK_RETURN));
        }
        let (body, from) = gives(&self.here(), value, statements, Some(tail));
        self.composed(
            |gives| {
                Step::Block(Block {
                    at: value.at,
                    body,
                    from: Some(from),
                    gives: Some(gives),
                    shared: None,
                })
            },
            value,
        )
    }

    /// Pushes the step `made` of `value`, given the output it has.
    fn composed(&mut self, made: impl FnOnce(Output) -> Step, value: &Expr) -> Operand {
        let name = self.next();
        self.steps.push(made(Output::Value {
            name,
            ty: value.ty.clone(),
        }));
        Operand::Temp { name }
    }
}

/// `statements` and then `given`, as a connection of the type of `value`
/// (FN-3), in a last statement of its own. One that gives nothing never
/// ticks (CTRL-13).
fn gives(
    site: &Site,
    value: &Expr,
    statements: &[Stmt],
    given: Option<&Expr>,
) -> (Vec<Statement>, Operand) {
    let (mut body, bound) = statement::run_with_tail(site, statements, given, false);
    let refused = statement::result_after_case_refusal(&mut body);
    let site = Site {
        bound: &bound,
        ..*site
    };
    let mut last = Builder::new(&site);
    let at = given.map_or(value.at, |given| given.at);
    let from = match given.filter(|_| !refused) {
        Some(given) => last.taken(given, &value.ty),
        None => last.silent(at, &value.ty),
    };
    body.push(Statement {
        at,
        steps: last.steps,
        ends: false,
        discarded_call: false,
    });
    (body, from)
}

impl Arm {
    /// Its statements before the last, and the last with what it gives.
    /// `None` where the arm gives nothing.
    pub fn given(&self) -> Option<(&[Statement], &Statement, &Operand)> {
        let (last, before) = self.body.split_last()?;
        Some((before, last, self.gives.as_ref()?))
    }

    /// CTRL-13: true where it gives a connection that never ticks, for an
    /// `if` with no `else`.
    pub fn silent(&self) -> bool {
        self.given()
            .is_some_and(|(_, last, from)| last.silent(from))
    }

    /// FN-3: true where it gives an ordinary value, as a constant.
    pub fn constant(&self) -> bool {
        self.given()
            .is_some_and(|(_, last, from)| last.constant(from))
    }
}

/// UNIT-12: "A `switch` case has no scope of its own: its statements bind
/// in the block around the `switch`". The locals the cases of `statement`,
/// a `switch`, bind that `statements`, the whole body, name outside it,
/// less those a `switch` around it has declared, `hoisted`.
pub fn outliving(statement: &Stmt, statements: &[Stmt], hoisted: &[LocalId]) -> Vec<LocalId> {
    outliving_with(statement, hoisted, &std::sync::OnceLock::new(), statements)
}

/// UNIT-12: count the enclosing body's uses once, on its first case binding.
pub(crate) fn outliving_with(
    statement: &Stmt,
    hoisted: &[LocalId],
    counts: &std::sync::OnceLock<HashMap<LocalId, usize>>,
    statements: &[Stmt],
) -> Vec<LocalId> {
    let mut bound = Vec::new();
    case_bindings(std::slice::from_ref(statement), false, &mut bound);
    bound.retain(|local| !hoisted.contains(local));
    if bound.is_empty() {
        return bound;
    }
    let all = counts.get_or_init(|| mentions(statements));
    let inside = mentions(std::slice::from_ref(statement));
    bound.retain(|local| all.get(local) > inside.get(local));
    bound
}

/// Collects declarations in the same lexical scope, including nested cases
/// (UNIT-12). Ordinary switches hoist only through other ordinary switches.
/// A temporal switch's escape check also looks through child graphs (CTRL-15)
/// and includes store bindings introduced by an injection (FN-9, CAP-6).
pub(crate) fn case_bindings(statements: &[Stmt], include_temporal: bool, out: &mut Vec<LocalId>) {
    for statement in statements {
        match statement {
            Stmt::Declare { local, .. } => out.push(*local),
            Stmt::Inject { local, .. } if include_temporal => out.push(*local),
            Stmt::Switch {
                selector,
                cases,
                default,
                ..
            } if include_temporal || !selector.is_connection() => {
                for case in cases {
                    case_bindings(&case.body, include_temporal, out);
                }
                if let Some(default) = default {
                    case_bindings(default, include_temporal, out);
                }
            }
            _ => {}
        }
    }
}

/// UNIT-12. The surrounding switch already declared each hoisted local.
/// Keep only its initialization, borrowing all other statements so nested
/// switches can be lowered without copying their arms.
pub(crate) fn hoisted_statement<'a>(
    statement: &'a Stmt,
    hoisted: &[LocalId],
    locals: &[Local],
) -> Option<Cow<'a, Stmt>> {
    if let Stmt::Declare { local, value } = statement
        && hoisted.contains(local)
    {
        return value.as_ref().map(|value| {
            Cow::Owned(Stmt::Assign {
                local: *local,
                operator: None,
                value: value.clone(),
                at: locals[*local].at,
            })
        });
    }
    Some(Cow::Borrowed(statement))
}

/// The owned statements of a case or default after hoisting (UNIT-12).
pub fn hoisted_body(statements: &[Stmt], hoisted: &[LocalId], locals: &[Local]) -> Vec<Stmt> {
    if hoisted.is_empty() {
        return statements.to_vec();
    }
    statements
        .iter()
        .filter_map(|statement| hoisted_statement(statement, hoisted, locals))
        .map(Cow::into_owned)
        .collect()
}

/// How many times `statements` name each local, at any depth: each
/// read of it, including each anonymous capture (FN-14), and each assignment
/// to it.
fn mentions(statements: &[Stmt]) -> HashMap<LocalId, usize> {
    let mut found = HashMap::new();
    let mut name = |local: &LocalId| *found.entry(*local).or_insert(0) += 1;
    walk_statement_nodes(statements, &mut |node| match node {
        Node::Expression(Expr {
            kind: ExprKind::Local(read) | ExprKind::Narrowed(read),
            ..
        })
        | Node::Statement(Stmt::Assign { local: read, .. }) => name(read),
        Node::Expression(expression) => anonymous_captures(expression).iter().for_each(&mut name),
        Node::Statement(Stmt::Declare { .. }) => note(Work::MentionedDeclaration),
        Node::Statement(_) => {}
    });
    found
}
