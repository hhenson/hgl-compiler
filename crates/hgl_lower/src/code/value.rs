//! Ordinary expressions in concrete bodies. A typed container can lower
//! one value here, using the same decisions as a written hook (#3556).

use super::{
    Block, Call, Calls, Collection, Compare, Element, Format, Lower, Make, Member, Part, Reads,
    Source,
};
use crate::copies::changes_in;
use crate::graphs::{plain, returning};
use crate::runs::Compared;
use hgl_analyser::hir::{
    BinaryOperator, EndpointOperation, ErrorPart, Expr, ExprKind, Local, LocalId, Node, Raise,
    Stmt, UnaryOperator, Value as Literal,
};
use hgl_analyser::{Program, Type};
use hgl_diagnostics::Location;

/// EXPR-34: the single input evaluated before a test, cast or proof.
/// A target without struct operations still visits it for diagnostics.
pub fn struct_operand(value: &Expr) -> Option<&Expr> {
    match &value.kind {
        ExprKind::StructTest { value, .. }
        | ExprKind::StructCast { value, .. }
        | ExprKind::CastPresence { value, .. }
        | ExprKind::ProvedStruct(value) => Some(value),
        _ => None,
    }
}

/// A value and its conservative effects, including conditional operands (EXPR-2).
#[derive(Debug, Clone)]
pub struct Value {
    /// Where this operation can fail (ERR-17.3).
    pub at: Location,
    /// The concrete type before fitting the value to its place.
    pub ty: Type,
    /// Evaluation may fail, including contextual reads.
    pub fails: bool,
    /// Evaluation may run statements or assign a place through a call.
    pub changes: bool,
    /// Every path gives null (TYPE-14).
    pub null_only: bool,
    /// The operation and its operands.
    pub kind: ValueKind,
    /// TIME-1, TIME-9. The part of an input, or the entry of the result, that a
    /// typed value reads or asks.
    pub part: Option<Box<Part>>,
    /// EXPR-7, EXPR-8. The part of an ordinary value that a typed value reads.
    pub member: Option<Box<Member>>,
    /// OPS-2, TYPE-14. The two operands of a typed `==` or `!=` of nullable values.
    pub compare: Option<Box<Compare>>,
    /// TYPE-5, EXPR-8. What a typed construction is made of.
    pub make: Option<Box<Make>>,
    /// EXPR-9, EXPR-17, TYPE-16. What a typed set, dictionary or change of one is, or a
    /// list made by a loop.
    pub collection: Option<Box<Collection>>,
    /// TYPE-7. The number or the name that a typed value of an enum is the member of.
    pub enum_from: Option<Box<Value>>,
    /// ERR-2 to ERR-4, ERR-14. What a typed value does with a result or an error, or a
    /// read of this cycle's window change.
    pub result_op: Option<ResultOp>,
    /// TIME-9, END-5. What a typed value asks or changes of what wakes its node.
    pub waking: Option<Waking>,
}

/// TIME-9, END-5. What a hook asks or changes of what wakes its node.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Waking {
    /// `scheduled()`: whether the node's timer woke the evaluation, as it was entered
    /// (TIME-11).
    Scheduled,
    /// `activate` where the flag holds, and `passivate`: for these inputs.
    Switch(bool, Vec<LocalId>),
}

/// ERR-2 to ERR-4, END-9, TST-16. An operation on a result or an error, what a window
/// published or lost, or what an `eval` recorded and how that compares (TST-4).
#[derive(Debug, Clone)]
pub enum ResultOp {
    /// Test success when true, failure otherwise.
    Test(bool, Box<Value>),
    /// ERR-2. `ok` of its payload when true, `err` otherwise.
    Made(bool, Box<Value>),
    /// ERR-4. An `error` of its message and, where one is written, its code.
    Error {
        /// The message, a `str`.
        message: Box<Value>,
        /// The code, a `str?`.
        code: Option<Box<Value>>,
        /// EXPR-2. The code is written first, and so is evaluated first.
        code_first: bool,
    },
    /// ERR-4. A part of an error or of its context.
    Part(ErrorPart, Box<Value>),
    /// END-3. The value arriving in the input window.
    Arrival(LocalId),
    /// END-9. The value leaving the input window.
    Departure(LocalId),
    /// TST-16. The publications of the trace that a test binds to this local, each with
    /// its time, for a `const fn`.
    Recorded(LocalId),
    /// TST-4. Whether two traces of a test are the same, where that is a value.
    Compared(Box<Compared>),
}

impl Value {
    /// TYPE-14. The null of `ty`, for what the program leaves out at `at`.
    pub(super) fn null(at: Location, ty: Type) -> Self {
        Self {
            at,
            ty,
            fails: false,
            changes: false,
            null_only: true,
            kind: ValueKind::Literal(Constant::Written(Literal::Null)),
            part: None,
            member: None,
            compare: None,
            make: None,
            collection: None,
            enum_from: None,
            result_op: None,
            waking: None,
        }
    }

    /// FMT-2. The checked plan, if this is a resolved renderer.
    pub fn format(&self) -> Option<&Format> {
        match &self.kind {
            ValueKind::Format(Ok(plan)) => Some(plan),
            _ => None,
        }
    }
}

/// An ordinary expression. Only unmoved forms retain a typed subtree.
#[derive(Debug, Clone)]
pub enum ValueKind {
    /// LEX-7 to LEX-12, TYPE-7, UNIT-13.
    Literal(Constant),
    /// A whole local, including an input or out (TIME-1, TIME-7).
    Read(LocalId),
    /// ERR-12. Read the payload of a local proved present.
    Proved(LocalId),
    /// TIME-9, END-7. None names all inputs, Some keeps written order.
    Ask(EndpointOperation, Option<Vec<LocalId>>),
    /// EXPR-5, NUM-1, TYPE-8, TYPE-14, GEN-6d. Widen to the type of this value.
    Convert(Box<Value>),
    /// ERR-15. A failed result gives null.
    OrNull(Box<Value>),
    /// ERR-5, ERR-12, ERR-15. Read a payload at this site.
    Take(Taken, Box<Value>),
    /// ERR-12. The operand tested against null and whether equality was asked.
    TestNull(Box<Value>, bool, Tested),
    /// EXPR-6. Boolean negation.
    Not(Box<Value>),
    /// EXPR-6. Evaluate the right only if the left holds.
    And(Box<Value>, Box<Value>),
    /// EXPR-6. Evaluate the right only if the left does not hold.
    Or(Box<Value>, Box<Value>),
    /// CTRL-10. Only the selected branch runs. An absent else gives null.
    If(Box<Selection>, Flow),
    /// CTRL-5. Statements and the value they precede.
    Do(Block, Option<Box<Value>>, Flow),
    /// EXPR-2, EXPR-13, UNIT-8. An operator, a function or a candidate.
    Call(Box<Call>),
    /// FMT-2. A renderer or the reason its pattern could not be bound.
    Format(Result<Box<Format>, super::FormatFailure>),
    /// EXPR-7, TYPE-11. Read one element of a list or window.
    Element(Box<Element>),
    /// A construction, path or another form awaiting its slice.
    Typed(Box<Expr>),
}

/// What a value does, for a target that reads no typed tree. A target asks these first,
/// whatever the kind of the value, and not where lowering keeps the answer.
impl Value {
    /// TIME-1, TIME-9. The part of an input, of the result or of a local that it reads,
    /// asks or changes.
    pub fn part(&self) -> Option<&Part> {
        self.part.as_deref()
    }

    /// EXPR-7, EXPR-8. The part of an ordinary value that it reads. A part of a local can
    /// be a [`part`](Self::part) too.
    pub fn member(&self) -> Option<&Member> {
        self.member.as_deref()
    }

    /// OPS-2, TYPE-14. The `==` or `!=` of nullable values that it is.
    pub fn compare(&self) -> Option<&Compare> {
        self.compare.as_deref()
    }

    /// TYPE-5, EXPR-8. What it is put together from.
    pub fn make(&self) -> Option<&Make> {
        self.make.as_deref()
    }

    /// EXPR-9, EXPR-17, TYPE-16. The set, the dictionary, the change of one or the list
    /// made by a loop that it is.
    pub fn collection(&self) -> Option<&Collection> {
        self.collection.as_deref()
    }

    /// TYPE-7. The `i64` or the `str` of `Side(1)` or `Side("buy")`. Its member is this
    /// value, and one that no member has fails with `enum.no_member`.
    pub fn enum_from(&self) -> Option<&Value> {
        self.enum_from.as_deref()
    }

    /// ERR-2 to ERR-4, ERR-14. What it does with a result or an error, or reads of this
    /// cycle's window change.
    pub fn result_op(&self) -> Option<&ResultOp> {
        self.result_op.as_ref()
    }

    /// TIME-9, END-5. What it asks or changes of what wakes its node.
    pub fn waking(&self) -> Option<&Waking> {
        self.waking.as_ref()
    }
}

impl Value {
    /// A local named directly, before or after refinement (ERR-12).
    pub fn local(&self) -> Option<LocalId> {
        match self.kind {
            ValueKind::Read(id) | ValueKind::Proved(id) => Some(id),
            _ => None,
        }
    }

    /// The typed form of a value that lowering keeps as it is written.
    pub fn expression(&self) -> Option<&Expr> {
        match &self.kind {
            ValueKind::Typed(expr) => Some(expr),
            _ => None,
        }
    }

    /// CTRL-10. Each branch supplies a value without an implicit else.
    pub fn complete(&self) -> bool {
        match &self.kind {
            ValueKind::If(arms, _) => {
                arms.then.complete() && arms.otherwise.as_ref().is_some_and(Self::complete)
            }
            ValueKind::Do(_, tail, _) => tail.as_deref().is_some_and(Self::complete),
            _ => true,
        }
    }

    /// Visit the possible results of a whole publication, skipping
    /// conditions and preceding statements (TIME-7).
    pub fn any_result(&self, test: &mut impl FnMut(&Self) -> bool) -> bool {
        match &self.kind {
            ValueKind::If(arms, _) => {
                arms.then.any_result(test)
                    || arms
                        .otherwise
                        .as_ref()
                        .is_some_and(|arm| arm.any_result(test))
            }
            ValueKind::Do(_, tail, _) => tail.as_ref().is_some_and(|tail| tail.any_result(test)),
            _ => test(self),
        }
    }

    /// CTRL-5, CTRL-10. Returning flow marks a possible exit. Check that every
    /// path leaves, following only the left operand of a short circuit (EXPR-6).
    pub(super) fn leaves(&self) -> bool {
        use ValueKind as K;
        match &self.kind {
            K::Convert(of)
            | K::Take(Taken::Nullable, of)
            | K::TestNull(of, _, Tested::Optional | Tested::Null | Tested::Present)
            | K::Not(of)
            | K::And(of, _)
            | K::Or(of, _) => of.leaves(),
            // UNIT-7: a parameter default can only leave its own scope.
            K::Call(call) => call.arguments.iter().any(|argument| {
                !matches!(argument.source, Source::Default(_)) && argument.value.leaves()
            }),
            K::If(arms, Flow::Returning(_)) => {
                arms.cond.leaves()
                    || (arms.then.leaves() && arms.otherwise.as_ref().is_some_and(Self::leaves))
            }
            K::Do(block, tail, Flow::Returning(_)) => {
                block.leaves() || tail.as_deref().is_some_and(Self::leaves)
            }
            // EXPR-2: a call of `format` evaluates each, as any call does, and
            // a read of an element both its list and its index.
            K::Format(Ok(plan)) => plan
                .arguments
                .iter()
                .any(|argument| argument.value.leaves()),
            K::Element(of) => of.list.leaves() || of.index.leaves(),
            _ => false,
        }
    }

    /// ERR-12, CTRL-10. Test declared bindings before refinement. An
    /// untyped compound operand can give null or exit the enclosing body.
    /// TYPE-14. An omission marker leaves the held value's own nullability
    /// to decide the test. TYPE-12. A field of a struct can make it that marker, so
    /// `declared` gives the type with a marker already taken off where the
    /// program is at hand (`hgl_analyser::omission_removed`).
    pub(crate) fn tested_as<'a>(&self, declared: impl Fn(LocalId) -> &'a Type) -> Tested {
        if self.null_only
            || (self.ty.is_untold()
                && matches!(
                    self.kind,
                    ValueKind::If(_, Flow::Returning(_)) | ValueKind::Do(_, _, Flow::Returning(_))
                ))
        {
            Tested::Null
        } else if let Some(id) = self.local()
            && matches!(super::declared_read(declared(id)), Type::Nullable(_))
        {
            Tested::Binding(id)
        } else if matches!(self.ty, Type::Nullable(_)) {
            Tested::Optional
        } else {
            Tested::Present
        }
    }
}

/// The three sources of a literal value.
#[derive(Debug, Clone)]
pub enum Constant {
    /// The decoded literal.
    Written(Literal),
    /// GEN-8, TYPE-14. A null already placed at its parameter's nullable type.
    PlacedNull,
    /// UNIT-13. The module and declaration, evaluated on first use.
    Named(usize, usize),
    /// TYPE-7. The module, enum and member.
    Member(usize, usize, usize),
}

impl Constant {
    /// UNIT-13. Expose only decoded literals whose initializer cannot fail.
    pub fn literal(program: &Program, module: usize, declaration: usize) -> Option<&Literal> {
        if !Self::simple_initializer(program, module, declaration) {
            return None;
        }
        let constant = program.modules[module].constants[declaration].as_ref()?;
        match &constant.value.kind {
            ExprKind::Literal(value) => Some(value),
            _ => None,
        }
    }

    /// UNIT-13, LEX-12. Is the named initializer itself a literal
    /// requiring no run-time check?
    pub fn simple_initializer(program: &Program, module: usize, declaration: usize) -> bool {
        program.modules[module]
            .constants
            .get(declaration)
            .and_then(Option::as_ref)
            .is_some_and(|constant| {
                matches!(constant.value.kind, ExprKind::Literal(_))
                    && !crate::calls::may_fail(&constant.value)
            })
    }
}

/// What a comparison with null tests (ERR-12, TYPE-14).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tested {
    /// Evaluate the operand, which gives null if it completes.
    Null,
    /// Test a binding as declared, even after narrowing.
    Binding(LocalId),
    /// Test a computed optional.
    Optional,
    /// Evaluate for effects, then report present.
    Present,
}

/// How to take a payload (ERR-3, ERR-5, ERR-12).
#[derive(Debug, Clone, Copy)]
pub enum Taken {
    /// Check a nullable. The enclosing body handles a null failure.
    Nullable,
    /// Read a child proved present (ERR-12, ERR-14).
    PresentChild,
    /// Check a result. The enclosing body handles its error.
    Result,
    /// The success payload of a proved result.
    Success,
    /// The error payload of a proved result.
    Error,
}

/// ERR-5, ERR-12. Propagation in a value function or a still-typed owner. Only a value
/// function can return an error. Its E can admit a result failure
/// without admitting the built-in error of a null read.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Propagation {
    /// A checked result can return from this body.
    pub result: bool,
    /// A null read can return from this body.
    pub nullable: bool,
}

impl Propagation {
    /// Collect the owner's propagation needs once, outside its closed values.
    pub fn of(statements: &[Stmt]) -> Self {
        let mut owner = Self::default();
        hgl_analyser::hir::walk_statements(statements, &mut |expr| owner.observe(expr));
        owner
    }

    /// Include a typed guard under the same error handler as its body.
    pub fn observe(&mut self, expr: &Expr) {
        match expr.kind {
            ExprKind::Raised {
                raise: Raise::Return,
                ..
            } => self.result = true,
            ExprKind::NullRead {
                raise: Raise::Return,
                ..
            } => self.nullable = true,
            _ => {}
        }
    }
}

/// A choice used as a value (CTRL-10).
#[derive(Debug, Clone)]
pub struct Selection {
    /// Evaluated once before either branch.
    pub cond: Value,
    /// The true arm.
    pub then: Value,
    /// The false arm, including a direct else-if.
    pub otherwise: Option<Value>,
}

/// Control flow through a value (CTRL-10, EXPR-2).
#[derive(Debug, Clone, Copy)]
pub enum Flow {
    /// Each arm is an expression alone.
    Plain,
    /// The arms run statements and give values.
    Statements,
    /// A path returns from the enclosing body. The flag records whether
    /// evaluation can change a binding or endpoint outside this value.
    Returning(bool),
}

/// The context of an expression in a concrete body.
pub struct Values<'a> {
    /// Declarations for mutation analysis.
    pub program: &'a Program,
    /// Bindings in this body.
    pub locals: &'a [Local],
    /// Reader-specific checks (ERR-15).
    pub reads: &'a dyn Reads,
    /// TIME-9a.3. The names that a loop binds to a child with no whole value.
    /// Only a target that writes typed loops says which.
    pub shown: &'a [LocalId],
    /// TIME-3. The enclosing handler selects modified([]).
    pub selected_empty: bool,
    /// What a call is bound with.
    pub calls: Calls<'a>,
}

impl Lower<'_> {
    pub(crate) fn values(&self) -> Values<'_> {
        Values {
            program: self.program,
            locals: &self.body.locals,
            reads: self,
            shown: &[],
            selected_empty: self.selected_empty,
            calls: Calls {
                copies: self.copies,
                ..self.calls
            },
        }
    }
}

impl Values<'_> {
    /// Lower a value, retaining one typed leaf where lowering stops.
    pub fn value(&self, expr: &Expr) -> Value {
        self.lower(expr).unwrap_or_else(|| {
            let mut value = Value {
                result_op: self.result_op(expr),
                waking: self.waking(expr),
                ..self.typed(expr)
            };
            if self.reads.plans_parts() {
                let selectors = &self.calls.pending.selectors;
                let before = selectors.open();
                value.part = self.part(expr).map(Box::new);
                value.member = self.member(expr).map(Box::new);
                value.compare = self.compare(expr).map(Box::new);
                value.make = self.make(expr).map(Box::new);
                value.collection = self.collection(expr).map(Box::new);
                if let ExprKind::EnumFrom { value: from, .. } = &expr.kind {
                    value.enum_from = Some(Box::new(self.apart(from)));
                }
                selectors.close(before);
            }
            value
        })
    }

    /// What `expr` asks or changes of what wakes its node. `None` for any other
    /// expression, and for a part of an input.
    pub(super) fn waking(&self, expr: &Expr) -> Option<Waking> {
        let ExprKind::Endpoint { operation, inputs } = &expr.kind else {
            return None;
        };
        let inputs = || {
            inputs.clone().unwrap_or_else(|| {
                let locals = 0..self.locals.len();
                locals.filter(|&local| self.reads.input(local)).collect()
            })
        };
        match operation {
            EndpointOperation::Scheduled => Some(Waking::Scheduled),
            EndpointOperation::Activate => Some(Waking::Switch(true, inputs())),
            EndpointOperation::Passivate => Some(Waking::Switch(false, inputs())),
            _ => None,
        }
    }

    /// ERR-14. Keep the distinction between a checked delta and a bare
    /// read in the type of the enclosing value.
    fn result_op(&self, expr: &Expr) -> Option<ResultOp> {
        let read = match &expr.kind {
            ExprKind::TagTest { success, value } => {
                return Some(ResultOp::Test(*success, Box::new(self.apart(value))));
            }
            ExprKind::Tagged { success, payload } => {
                return Some(ResultOp::Made(*success, Box::new(self.apart(payload))));
            }
            ExprKind::Error { message, code } => {
                let code = code.as_deref();
                return Some(ResultOp::Error {
                    message: Box::new(self.apart(message)),
                    code: code.map(|code| Box::new(self.apart(code))),
                    code_first: code.is_some_and(|code| code.at.span.start < message.at.span.start),
                });
            }
            ExprKind::ErrorPart { base, part } => {
                return Some(ResultOp::Part(*part, Box::new(self.apart(base))));
            }
            ExprKind::Publications(trace) => return trace.local_read().map(ResultOp::Recorded),
            ExprKind::TraceCompare { .. } => {
                return Compared::of(expr, self).map(|of| ResultOp::Compared(Box::new(of)));
            }
            ExprKind::CheckedDelta(read) => read.as_ref(),
            _ => expr,
        };
        if let ExprKind::Call {
            callee, arguments, ..
        } = &read.kind
        {
            let (module, declaration) = callee.declaration()?;
            let operation = self.calls.operations.get(module, declaration)?;
            let [argument] = arguments.as_slice() else {
                return None;
            };
            let ExprKind::EndpointOf(local) = argument.value.kind else {
                return None;
            };
            return (operation.get().name == "removed_value"
                && self.reads.input(local)
                && matches!(self.locals[local].ty, Type::RollingWindow { .. }))
            .then_some(ResultOp::Departure(local));
        }
        let ExprKind::Endpoint {
            operation: EndpointOperation::DeltaValue,
            inputs: Some(inputs),
        } = &read.kind
        else {
            return None;
        };
        let [local] = inputs.as_slice() else {
            return None;
        };
        (self.reads.input(*local) && matches!(self.locals[*local].ty, Type::RollingWindow { .. }))
            .then_some(ResultOp::Arrival(*local))
    }

    /// `expr` as a typed leaf.
    pub(super) fn typed(&self, expr: &Expr) -> Value {
        self.finish(expr, ValueKind::Typed(Box::new(expr.clone())))
    }

    fn finish(&self, expr: &Expr, kind: ValueKind) -> Value {
        use ValueKind as K;
        // EXPR-2, FN-15. A call may assign, or hold a typed leaf that does.
        let changes = match &kind {
            K::Typed(_) | K::Call(_) | K::Format(_) => {
                crate::calls::changes_in_scope(self.program, self.locals, expr)
            }
            K::Literal(_) | K::Read(_) | K::Proved(_) | K::Ask(..) => false,
            K::Not(of) | K::Convert(of) | K::OrNull(of) | K::TestNull(of, ..) | K::Take(_, of) => {
                of.changes
            }
            K::Element(of) => of.list.changes || of.index.changes,
            K::And(a, b) | K::Or(a, b) => a.changes || b.changes,
            K::If(arms, _) => {
                arms.cond.changes
                    || arms.then.changes
                    || arms.otherwise.as_ref().is_some_and(|v| v.changes)
            }
            K::Do(block, tail, _) => {
                !block.statements.is_empty() || tail.as_ref().is_some_and(|v| v.changes)
            }
        };
        let at = if matches!(kind, K::Call(_)) {
            crate::wire::binary_symbol(self.program, expr).unwrap_or(expr.at)
        } else {
            expr.at
        };
        Value {
            at,
            null_only: null_only(expr),
            ty: expr.ty.clone(),
            fails: self.reads.may_fail_here(expr),
            changes,
            kind,
            part: None,
            member: None,
            compare: None,
            make: None,
            collection: None,
            enum_from: None,
            result_op: None,
            waking: None,
        }
    }

    /// CTRL-10. `expr`, a block that stands as a statement, whose value is dropped.
    pub(super) fn discarded_block(&self, expr: &Expr) -> Value {
        let block = self.discarded(expr);
        let flow = self.flow(expr, block.statements.is_empty());
        self.finish(expr, ValueKind::Do(block, None, flow))
    }

    fn flow(&self, expr: &Expr, simple: bool) -> Flow {
        if returning(Some(expr)) {
            Flow::Returning(assigns_outside(self.program, self.locals, expr))
        } else if simple {
            Flow::Plain
        } else {
            Flow::Statements
        }
    }

    /// Lower a recognised root. Typed callers can borrow an unmoved
    /// root in place, without copying its entire subtree.
    pub fn lower(&self, expr: &Expr) -> Option<Value> {
        use ValueKind as K;
        if self.calls.written == Some(expr) {
            return None;
        }
        let part = |expr: &Expr| Box::new(self.value(expr));
        let kind = match &expr.kind {
            ExprKind::Call {
                callee, arguments, ..
            } => {
                if let Some(renderer) = hgl_analyser::formatting::renderer(self.program, callee) {
                    // CTRL-10. Keep the same return information as the enclosing
                    // choice's flow even when the renderer drops its arguments.
                    let plan = self
                        .format(expr, renderer)
                        .map_err(|reason| super::FormatFailure {
                            reason,
                            exits: returning(Some(expr)),
                        });
                    return Some(self.finish(expr, K::Format(plan)));
                }
                // GEN-6d, FN-17: only the inner call has the candidate's type.
                // This also covers the value call inside a lifted node (FN-6).
                let (actual, steps) = crate::calls::result_steps(self.program, callee, &expr.ty);
                let call = self.call(expr, callee, arguments);
                let mut value = self.finish(expr, K::Call(Box::new(call)));
                if !steps.is_empty() {
                    value.ty = actual.clone();
                    for ty in steps {
                        value = self.finish(expr, K::Convert(Box::new(value)));
                        value.ty = ty.clone();
                        value.null_only = false;
                    }
                }
                return Some(value);
            }
            ExprKind::Literal(value) => K::Literal(Constant::Written(value.clone())),
            ExprKind::NullableValue(inner) => K::Literal(match inner.kind.placed_literal()? {
                Literal::Null => Constant::PlacedNull,
                value => Constant::Written(value.clone()),
            }),
            ExprKind::Constant {
                module,
                declaration,
            } => K::Literal(Constant::Named(*module, *declaration)),
            ExprKind::EnumMember {
                module,
                declaration,
                member,
            } => K::Literal(Constant::Member(*module, *declaration, *member)),
            ExprKind::Index { .. } => K::Element(Box::new(self.element(expr)?)),
            ExprKind::Local(local) => K::Read(*local),
            ExprKind::Narrowed(local) => K::Proved(*local),
            ExprKind::Endpoint { operation, inputs } if question(*operation) => {
                if self.selected_empty
                    && *operation == EndpointOperation::Modified
                    && inputs.as_ref().is_some_and(Vec::is_empty)
                {
                    K::Literal(Constant::Written(Literal::Bool(true)))
                } else {
                    K::Ask(*operation, inputs.clone())
                }
            }
            ExprKind::Widen(value) => {
                crate::check::debug_widening(self.program, &value.ty, &expr.ty);
                K::Convert(part(value))
            }
            ExprKind::OrNull { result, .. } => K::OrNull(part(result)),
            ExprKind::Raised { result, .. } => K::Take(Taken::Result, part(result)),
            ExprKind::NullRead { value, .. } => K::Take(Taken::Nullable, part(value)),
            ExprKind::PresentChild(value) => K::Take(Taken::PresentChild, part(value)),
            ExprKind::Payload { result, success } => K::Take(
                if *success {
                    Taken::Success
                } else {
                    Taken::Error
                },
                part(result),
            ),
            ExprKind::Unary {
                operator: UnaryOperator::Not,
                operand,
            } => K::Not(part(operand)),
            ExprKind::Binary {
                operator,
                left,
                right,
                ..
            } => match operator {
                BinaryOperator::And => K::And(part(left), part(right)),
                BinaryOperator::Or => K::Or(part(left), part(right)),
                BinaryOperator::Equal | BinaryOperator::NotEqual => {
                    let equal = *operator == BinaryOperator::Equal;
                    let tested = if is_null(left) {
                        right
                    } else if is_null(right) {
                        left
                    } else {
                        return None;
                    };
                    let tested = part(tested);
                    let test = tested.tested_as(|id| {
                        hgl_analyser::omission_removed(self.program, &self.locals[id].ty)
                    });
                    K::TestNull(tested, equal, test)
                }
                _ => return None,
            },
            ExprKind::If {
                condition,
                then,
                otherwise,
                ..
            } => K::If(
                Box::new(Selection {
                    cond: self.value(condition),
                    then: self.value(then),
                    otherwise: otherwise.as_deref().map(|arm| self.value(arm)),
                }),
                self.flow(expr, plain(then) && otherwise.as_deref().is_none_or(plain)),
            ),
            ExprKind::Block {
                statements, value, ..
            } => {
                let block = self.reads.value_block(statements, self.locals);
                K::Do(
                    block,
                    value.as_deref().map(part),
                    self.flow(expr, statements.is_empty()),
                )
            }
            _ => return None,
        };
        Some(self.finish(expr, kind))
    }
}

/// The endpoint operations which only ask a question (TIME-9, END-7).
pub fn question(operation: EndpointOperation) -> bool {
    matches!(
        operation,
        EndpointOperation::Valid
            | EndpointOperation::AllValid
            | EndpointOperation::Modified
            | EndpointOperation::LastModified
            | EndpointOperation::IsActive
    )
}

fn is_null(expr: &Expr) -> bool {
    matches!(expr.kind.placed_literal(), Some(Literal::Null))
}

/// CTRL-10, TYPE-14. Every possible value of this expression is null.
pub fn null_only(value: &Expr) -> bool {
    match &value.kind {
        ExprKind::Block {
            value: Some(tail), ..
        } => null_only(tail),
        ExprKind::NullableValue(inner) => null_only(inner),
        ExprKind::If {
            then, otherwise, ..
        } => null_only(then) && otherwise.as_deref().is_none_or(null_only),
        _ => is_null(value),
    }
}

/// True where evaluating `value` assigns a place bound outside it (EXPR-3,
/// FN-15), or changes an endpoint (END-4, END-5), which something evaluated
/// before it may have read.
fn assigns_outside(program: &hgl_analyser::Program, locals: &[Local], value: &Expr) -> bool {
    let mut inside = Vec::new();
    let mut endpoint = false;
    value.walk_nodes(&mut |node| match node {
        Node::Statement(Stmt::Declare { local, .. }) => inside.push(*local),
        Node::Expression(Expr {
            kind:
                ExprKind::Endpoint { operation, .. }
                | ExprKind::PackedEndpoint { operation, .. }
                | ExprKind::ChildEndpoint { operation, .. },
            ..
        }) => {
            endpoint |= matches!(
                operation,
                EndpointOperation::Activate
                    | EndpointOperation::Passivate
                    | EndpointOperation::Invalidate
            );
        }
        _ => {}
    });
    endpoint
        || (0..locals.len())
            .filter(|local| !inside.contains(local))
            .any(|local| changes_in(program, locals, value, local))
}
