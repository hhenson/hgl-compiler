//! Value code between analysis and the targets. Written node hooks use
//! this tree first (#3296, #3556), then value functions (#3782). Typed
//! leaves keep only the forms that have no lowered operation yet.

mod actions;
mod bind;
mod call;
mod collection;
mod element;
mod format;
mod function;
mod part;
mod value;
pub use actions::{Append, Effect, Otherwise, Over};
pub use bind::{Bind, Reads, by_value};
pub use call::{
    Argument, Call, Calls, DefaultRead, Endless, Endpoint, Expanding, Hold, Instance, Lent,
    MOST_DEFAULTS, Open, Pass, Pending, Scoped, Source, Stop, Target, entries_list,
};
pub(crate) use call::{isolated, isolated_statements};
pub use collection::{Changes, Collection, Comprehension, Move};
pub use element::{Element, ElementHold};
pub use format::{
    Format, FormatArgument, FormatConversion, FormatError, FormatFailure, FormatInput,
    FormatOption, FormatPart,
};
pub use function::{Anonymous, Check, Function, FunctionId, Functions, ListCall, Raises};
pub(crate) use function::{locals, standing_alone, within_checks};
pub use part::{Compare, Make, Member, Omitted, Part, Step};
pub use value::{
    Constant, Flow, Propagation, ResultOp, Selection, Taken, Tested, Value, ValueKind, Values,
    Waking, null_only, question, struct_operand,
};

use crate::copies::Copies;
use crate::graphs::always_returns;
use crate::instances::Concrete;
use crate::nodes::{is_input, is_out};
use crate::references::follow::Path;
use crate::wire::Reading;
use hgl_analyser::hir::{Body, Expr, ExprKind, LocalId, Stmt};
use hgl_analyser::{LocalKind, Program, Signature, Type};
use hgl_diagnostics::Location;

/// ERR-12, TYPE-9, TYPE-14. A hook reads the atomic payload. An outer
/// omission marker does not make that payload nullable.
pub(crate) fn declared_read(ty: &Type) -> &Type {
    match ty.omission_removed() {
        Type::Atomic(inner) => inner,
        ty => ty,
    }
}

/// A run of statements in source order (CTRL-5).
#[derive(Debug, Clone, Default)]
pub struct Block {
    /// A return with a value contributes two adjacent statements.
    pub statements: Vec<Statement>,
}

impl Block {
    /// CTRL-5. A tail following a leave on every path is a discarded expression.
    /// A typed statement of a hook leaves where its plan does. One without a plan
    /// leaves where it always returns, and so does an expression statement of a value
    /// function.
    pub fn leaves(&self) -> bool {
        self.statements
            .iter()
            .any(|statement| match statement.exit_action() {
                StatementKind::Leave | StatementKind::Give(_) => true,
                StatementKind::Let { value, .. }
                | StatementKind::Var {
                    value: Some(value), ..
                }
                | StatementKind::Set { value, .. }
                | StatementKind::Do { value, .. }
                | StatementKind::While { cond: value, .. }
                | StatementKind::Publish {
                    change: Change::Whole(value),
                    ..
                } => value.leaves(),
                StatementKind::If(choice) => {
                    choice.cond.leaves()
                        || (choice.then.leaves()
                            && choice.otherwise.as_ref().is_some_and(Block::leaves))
                }
                StatementKind::For { over, .. } => match over {
                    Over::Range { from, to } => from.leaves() || to.leaves(),
                    Over::Values { value, .. } => value.leaves(),
                },
                StatementKind::Switch {
                    on,
                    cases,
                    otherwise,
                    ..
                } => {
                    on.leaves()
                        || (cases.iter().all(|(_, arm)| arm.leaves())
                            && match otherwise {
                                Otherwise::Default(arm) => arm.leaves(),
                                Otherwise::Covered | Otherwise::Unmatched => true,
                            })
                }
                StatementKind::Append { parts, .. } => parts.iter().any(Value::leaves),
                StatementKind::SetPart { value, .. } => value.leaves(),
                StatementKind::Typed(statement) => {
                    always_returns(std::slice::from_ref(statement.as_ref()))
                }
                StatementKind::Designate { leaves, .. } => *leaves,
                StatementKind::Var { value: None, .. } => false,
            })
    }
}

/// One action, with the place of the original statement (ERR-17).
#[derive(Debug, Clone)]
pub struct Statement {
    /// Both parts of a return have the same location.
    pub at: Location,
    /// The action at this point in the block.
    pub kind: StatementKind,
    /// What a typed statement of a hook does, for a target that reads no typed
    /// tree: a `var` or a cell, the assignment of it or of a part of it, an expression
    /// that stands as a statement, a loop or a `switch` (CTRL-5, CTRL-6, CTRL-12, EXPR-3,
    /// FN-7, FN-15, TIME-6), and a write or an `invalidate` of a collection or part of the
    /// result (TIME-7, END-11), and the designation of a `ref` result (FN-16).
    /// Of a value function or a test, an assignment to a part of a local (EXPR-3), and
    /// of a value function also a block or another expression that stands as a
    /// statement (CTRL-10), as each pass of an unrolled loop does (CTRL-16).
    /// Of a hook or a value function, the binding of a name of such a loop in its pass.
    /// `None` for one that is lowered, and for a form that has no such plan yet.
    pub plan: Option<Box<StatementKind>>,
    /// CTRL-5. Whether it leaves where its typed form always returns, though it has a
    /// plan: an expression statement of a value function. hgraph writes that form, and
    /// drops what follows it only there.
    pub(crate) exits_typed: bool,
}

impl Statement {
    /// An action that is lowered.
    pub(crate) fn new(at: Location, kind: StatementKind) -> Self {
        Self {
            at,
            kind,
            plan: None,
            exits_typed: false,
        }
    }

    /// What it does: the plan of one that stays typed, where it has one.
    /// A target asks this, and not where lowering keeps the plan.
    pub fn action(&self) -> &StatementKind {
        match (&self.kind, &self.plan) {
            (StatementKind::Typed(_), Some(plan)) => plan,
            (kind, _) => kind,
        }
    }

    /// CTRL-5. What decides where it leaves: what it does, or its typed form where
    /// that one decides.
    fn exit_action(&self) -> &StatementKind {
        if self.exits_typed {
            &self.kind
        } else {
            self.action()
        }
    }
}

/// Statements of written hooks (TIME-5, TIME-7) and value functions (FN-1).
#[derive(Debug, Clone)]
pub enum StatementKind {
    /// EXPR-3. Bind an immutable local.
    Let {
        /// Body-local index.
        local: LocalId,
        /// Whether to keep a snapshot.
        bind: Bind,
        /// Initial value.
        value: Value,
    },
    /// EXPR-3. The local carries its declared type even without an initializer.
    Var {
        /// Function local.
        local: LocalId,
        /// Absent until the first assignment.
        value: Option<Value>,
    },
    /// EXPR-3. Replace a whole local.
    Set {
        /// Destination.
        local: LocalId,
        /// Evaluated before the write.
        value: Value,
    },
    /// EXPR-3, GEN-20a. Replace a part of a local. The steps are evaluated in
    /// order, then the value, and then the place is looked up. It stands only in
    /// a [plan](Statement::plan).
    SetPart {
        /// The local that holds the part.
        local: LocalId,
        /// The way to the part, the outermost step first.
        path: Vec<Step>,
        /// Evaluated before the write.
        value: Value,
        /// EXPR-18. For a compound assignment, where `value` reads the part: its
        /// operand at this place names it by the steps evaluated already.
        updates: Option<Location>,
    },
    /// FN-7, EXPR-18. Run a call for its effect.
    Do {
        /// Call including any conversion of its result.
        value: Value,
        /// What follows the call.
        effect: Effect,
    },
    /// TYPE-1. Compound assignment selected by the append pass.
    Append {
        /// Destination.
        local: LocalId,
        /// Operation.
        kind: Append,
        /// Independent pieces or the single right operand.
        parts: Vec<Value>,
    },
    /// CTRL-12. Test before each pass.
    While {
        /// Test.
        cond: Value,
        /// A return in the test affects the diagnostic for a prelude.
        returning: bool,
        /// One pass.
        body: Block,
    },
    /// CTRL-17. Evaluate the sequence once.
    For {
        /// Per-pass bindings in written order.
        binds: Vec<(LocalId, Bind)>,
        /// Sequence or bounds.
        over: Over,
        /// One pass.
        body: Block,
    },
    /// CTRL-6. Hold the selector for all comparisons.
    Switch {
        /// UNIT-12. Declarations shared with following statements.
        reserve: Block,
        /// Selector.
        on: Value,
        /// Constant labels and actions in written order.
        cases: Vec<(Value, Block)>,
        /// Action when no label matches.
        otherwise: Otherwise,
    },
    /// CTRL-10. Only the selected arm runs.
    If(Box<Choice>),
    /// TIME-7. Evaluate the change before publishing it.
    Publish {
        /// The endpoint being written.
        to: Place,
        /// The value it receives.
        change: Change,
    },
    /// FN-16, TIME-10. Give a `ref` result its designation: the `return` of an endpoint
    /// or an `out =` of one. It stands only in a [plan](Statement::plan).
    Designate {
        /// The temporal input that is named, or that a part of is.
        local: LocalId,
        /// How it is named. An index or a key is evaluated as the statement runs.
        path: Path<Box<Value>>,
        /// A `return`, which leaves the hook.
        leaves: bool,
    },
    /// FN-7. Leave the hook, skipping later handlers.
    Leave,
    /// FN-7, CTRL-5. End the value function with its result, or with none.
    Give(Option<Value>),
    /// The remaining forms, including partial writes and endpoint bindings.
    Typed(Box<Stmt>),
}

/// A conditional statement (CTRL-10).
#[derive(Debug, Clone)]
pub struct Choice {
    /// Evaluated once when the choice is reached.
    pub cond: Value,
    /// The branch for true.
    pub then: Block,
    /// The branch for false, if present.
    pub otherwise: Option<Block>,
    /// The alternative is a direct else-if, without an intervening block.
    pub chained: bool,
}

/// An output place (TIME-7). A return can publish without injecting out.
#[derive(Debug, Clone)]
pub struct Place {
    /// None means the implicit result, Some names the explicit out local.
    pub root: Option<LocalId>,
    /// Empty for a whole publication.
    /// A write of a part stays typed. Its [plan](Statement::plan)
    /// names a field, a position or the key of a dictionary entry first.
    pub path: Vec<Step>,
}

/// What a publication writes (TIME-7).
#[derive(Debug, Clone)]
pub enum Change {
    /// A value for the addressed place.
    Whole(Value),
}

/// What a `return` does in the body being lowered (FN-7).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Returns {
    /// It publishes a value, if any, and leaves the hook.
    Publishes,
    /// It gives the value function's result.
    Gives,
    /// There is none: the body is a test's (TST-3). Its runs, its assertions and
    /// its bindings of traces stay typed, and `runs` says what each does.
    Tests,
}

/// The context shared by a concrete node's hooks, or of a value function.
#[derive(Clone, Copy)]
pub(crate) struct Lower<'a> {
    /// Declarations used by the copy rule.
    pub(crate) program: &'a Program,
    /// Inputs and output of this instance.
    pub(crate) signature: &'a Signature,
    /// Typed owner of the locals.
    pub(crate) body: &'a Body,
    /// What its `return` does.
    pub(crate) returns: Returns,
    /// Copy analysis shared by reader variants.
    pub(crate) copies: &'a Copies,
    /// TYPE-1, UNIT-12. Append plans for a value function, and what a `switch` asks of
    /// the uses of its bindings.
    pub(crate) optimisations: Option<&'a crate::optimise::Optimisations>,
    /// TIME-3. The handler selected an empty list of inputs.
    pub(crate) selected_empty: bool,
    /// The conversions on this reader variant.
    pub(crate) reads: &'a [Reading],
    /// What its calls are bound with.
    pub(crate) calls: Calls<'a>,
}

impl<'a> Lower<'a> {
    /// The context of the body `concrete`, read as it is written, whose
    /// calls are bound with `calls`.
    pub(crate) fn of(
        program: &'a Program,
        concrete: &Concrete<'a>,
        returns: Returns,
        calls: Calls<'a>,
    ) -> Self {
        Self {
            program,
            signature: concrete.signature,
            body: concrete.body,
            copies: calls.copies,
            returns,
            optimisations: None,
            selected_empty: false,
            reads: &[],
            calls,
        }
    }

    /// The context of `body`, which gives the value of a function with this `signature`, or
    /// of a constant. `plans` are its append plans.
    pub(crate) fn gives(
        program: &'a Program,
        (signature, body): (&'a Signature, &'a Body),
        plans: &'a crate::optimise::Optimisations,
        calls: Calls<'a>,
    ) -> Self {
        Self {
            program,
            signature,
            body,
            copies: calls.copies,
            returns: Returns::Gives,
            optimisations: Some(plans),
            selected_empty: false,
            reads: &[],
            calls,
        }
    }
}

impl Reads for Lower<'_> {
    fn value_block(&self, statements: &[Stmt], _: &[hgl_analyser::hir::Local]) -> Block {
        self.block(statements)
    }

    fn plans_parts(&self) -> bool {
        true
    }

    fn effect(&self, expr: &Expr) -> Option<StatementKind> {
        if self.returns == Returns::Publishes {
            return None;
        }
        let (value, effect) = match &expr.kind {
            ExprKind::Call { callee, .. } => {
                (self.values().value(expr), Effect::of(self.program, callee))
            }
            // TST-8: a run that stands as a statement is the test plan's.
            ExprKind::Eval { .. } => return None,
            _ if self.returns != Returns::Tests => return None,
            // CTRL-10. Its tail is a statement too, which can be a run.
            ExprKind::Block { .. } => (self.values().discarded_block(expr), Effect::Void),
            _ => (self.values().value(expr), Effect::Drop),
        };
        Some(StatementKind::Do { value, effect })
    }

    fn effect_plan(&self, expr: &Expr) -> Option<StatementKind> {
        self.expression_plan(expr)
    }

    fn exits_typed(&self) -> bool {
        self.returns == Returns::Gives
    }

    fn input(&self, local: LocalId) -> bool {
        // FN-1. A value function's parameters are ordinary values.
        self.returns == Returns::Publishes
            && is_input(&self.body.locals, Some(self.signature), local)
    }

    fn checked(&self, local: LocalId) -> bool {
        is_out(&self.body.locals, local) || self.reads.iter().any(|read| read.parameter == local)
    }
}

/// TIME-7, FN-7. The actions of a whole-output statement, also used
/// in still-typed loops and lifted nodes. Only a return ends evaluation.
pub fn publication(
    statement: &Stmt,
    out: &dyn Fn(LocalId) -> bool,
    values: &Values,
    // `use<>` promises the iterator owns its actions and borrows neither argument.
) -> Option<impl Iterator<Item = Statement> + use<>> {
    let (at, root, value, updating) = match statement {
        Stmt::Return { value, at } => (*at, None, value.as_ref(), false),
        Stmt::Assign {
            local,
            operator,
            value,
            at,
        } if out(*local)
            && (operator.is_none() || matches!(values.locals[*local].ty, Type::Atomic(_))) =>
        {
            (*at, Some(*local), Some(value), operator.is_some())
        }
        _ => return None,
    };
    let publish = value.map(|value| {
        // EXPR-18, TYPE-9: the compound call reads the old payload after
        // its right operand, then its result is published whole.
        let pending = &values.calls.pending.updating;
        let previous = pending.replace(updating);
        let value = values.value(value);
        pending.set(previous);
        let to = Place {
            root,
            path: Vec::new(),
        };
        let change = Change::Whole(value);
        Statement::new(at, StatementKind::Publish { to, change })
    });
    let leave = root
        .is_none()
        .then_some(Statement::new(at, StatementKind::Leave));
    // Each Option contributes zero or one action, always in this order.
    Some(publish.into_iter().chain(leave))
}

impl Lower<'_> {
    /// Lower the statements of a hook or a value function in execution order.
    pub(crate) fn block(&self, statements: &[Stmt]) -> Block {
        self.actions(statements, &[])
    }

    fn actions(&self, statements: &[Stmt], hoisted: &[LocalId]) -> Block {
        let mut block = Block::default();
        for action in statements.iter().filter_map(|statement| {
            crate::choice::hoisted_statement(statement, hoisted, &self.body.locals)
        }) {
            let statement = action.as_ref();
            // FN-16. A designation remains typed until Change can express it.
            if self.returns == Returns::Publishes
                && !self.signature.reference
                && let Some(actions) = publication(
                    statement,
                    &|id| is_out(&self.body.locals, id),
                    &self.values(),
                )
            {
                block.statements.extend(actions);
                continue;
            }
            let at = crate::statement::statement_at(statement, &self.body.locals);
            if self.returns != Returns::Publishes
                && let Some(kind) = self.function_action(statement, hoisted)
            {
                block.statements.push(Statement::new(at, kind));
                continue;
            }
            let kind = match statement {
                // ERR-14. Holding a child endpoint needs its own binding form.
                Stmt::Declare {
                    local,
                    value: Some(value),
                } if self.body.locals[*local].kind == LocalKind::Let
                    && !matches!(self.body.locals[*local].ty, Type::Endpoint(_))
                    && !self.binds_trace(*local) =>
                {
                    self.binding(*local, value)
                }
                Stmt::Expr(expr) => self
                    .values()
                    .dropped(expr)
                    .unwrap_or_else(|| StatementKind::Typed(Box::new(statement.clone()))),
                Stmt::Return { value, .. } if self.returns == Returns::Gives => {
                    StatementKind::Give(value.as_ref().map(|value| self.values().value(value)))
                }
                Stmt::Return { value: None, .. } => StatementKind::Leave,
                _ => StatementKind::Typed(Box::new(statement.clone())),
            };
            let plan = matches!(kind, StatementKind::Typed(_))
                .then(|| match self.returns {
                    Returns::Publishes => self.hook_action(statement, hoisted),
                    Returns::Gives | Returns::Tests => self.ordinary_action(statement),
                })
                .flatten();
            block.statements.push(Statement {
                plan: plan.map(Box::new),
                exits_typed: matches!(statement, Stmt::Expr(_)) && self.exits_typed(),
                ..Statement::new(at, kind)
            });
        }
        block
    }

    /// EXPR-3. `local`, which names `value` from here on.
    fn binding(&self, local: LocalId, value: &Expr) -> StatementKind {
        let locals = &self.body.locals;
        let ty = &locals[local].ty;
        StatementKind::Let {
            local,
            bind: self.bind(self.program, locals, self.copies, local, ty, value),
            value: self.values().value(value),
        }
    }

    /// TST-16. Whether `local` is a trace that a test binds.
    fn binds_trace(&self, local: LocalId) -> bool {
        self.returns == Returns::Tests && matches!(self.body.locals[local].ty, Type::Trace { .. })
    }
}

impl Values<'_> {
    /// CTRL-10. An `if` that stands as a statement, whose value is dropped.
    /// Also handles calls for effect in functions. A branch's tail, including an
    /// else-if, runs in statement position. Borrow each arm so nested
    /// choices are traversed just once.
    pub fn dropped(&self, expr: &Expr) -> Option<StatementKind> {
        let ExprKind::If {
            condition,
            then,
            otherwise,
            ..
        } = &expr.kind
        else {
            return self.reads.effect(expr);
        };
        let arm = |expr| self.discarded(expr);
        Some(StatementKind::If(Box::new(Choice {
            cond: self.value(condition),
            then: arm(then),
            otherwise: otherwise.as_deref().map(arm),
            chained: otherwise
                .as_ref()
                .is_some_and(|arm| matches!(arm.kind, ExprKind::If { .. })),
        })))
    }
    /// The plan of an expression statement that stays typed: an `invalidate`
    /// (TIME-7, END-11), or what a hook or a value function runs for its effect
    /// (FN-7, CTRL-5).
    fn effect_plan(&self, expr: &Expr) -> Option<StatementKind> {
        self.invalidation(expr)
            .or_else(|| self.reads.effect_plan(expr))
    }

    /// CTRL-10. The statements of `expr`, a block or a branch whose value is
    /// dropped. Its tail is the last of them.
    fn discarded(&self, expr: &Expr) -> Block {
        let (statements, tail) = crate::graphs::parts(expr);
        let mut block = self.reads.value_block(statements, self.locals);
        if let Some(value) = tail {
            let kind = self.dropped(value);
            let plan = kind.is_none().then(|| self.effect_plan(value)).flatten();
            let typed = || StatementKind::Typed(Box::new(Stmt::Expr(value.clone())));
            block.statements.push(Statement {
                plan: plan.map(Box::new),
                exits_typed: self.reads.exits_typed(),
                ..Statement::new(value.at, kind.unwrap_or_else(typed))
            });
        }
        block
    }
}
