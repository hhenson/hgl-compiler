//! Target-independent changes that preserve the meaning of a typed body.
//!
//! Each pass gives emitters a plan for the forms it can improve. Keeping the
//! analysed body intact preserves its places and source spans for other passes.

use std::collections::{BTreeSet, HashMap};
use std::sync::OnceLock;

use hgl_analyser::hir::{
    BinaryOperator, Body, Expr, ExprKind, Form, LocalId, Node, Raise, Stmt, Value,
    walk_statement_nodes,
};
use hgl_analyser::{DeclarationKind, LocalKind, NamedKind, Program, Role, Scalar, Type};
use hgl_diagnostics::Location;

/// The optimisation passes available when a checked body is written.
pub struct Optimisations {
    text_variables: BTreeSet<LocalId>,
    /// UNIT-12: whole-body use counts for all switches in this function.
    pub(crate) mentions: OnceLock<HashMap<LocalId, usize>>,
}

impl Optimisations {
    /// Find the body's declared string variables. `var` parameters have
    /// the same local kind, but no declaration statement in the body.
    pub fn of(body: &Body) -> Self {
        let mut text_variables = BTreeSet::new();
        walk_statement_nodes(&body.statements, &mut |node| {
            if let Node::Statement(Stmt::Declare { local, .. }) = node
                && body.locals[*local].kind == LocalKind::Var
                && body.locals[*local].ty == Type::Scalar(Scalar::Str)
            {
                text_variables.insert(*local);
            }
        });
        Self {
            text_variables,
            mentions: OnceLock::new(),
        }
    }

    /// The pieces to append in place for a `str` variable's `+=` (TYPE-1,
    /// EXPR-3). More than one piece means the target can skip concatenation.
    /// The target is read after every piece is evaluated (EXPR-18).
    pub fn text_append<'s>(&self, program: &Program, statement: &'s Stmt) -> Option<Vec<&'s Expr>> {
        let Stmt::Assign {
            local,
            operator: Some(BinaryOperator::Add),
            value,
            ..
        } = statement
        else {
            return None;
        };
        if !self.text_variables.contains(local) {
            return None;
        }
        let core = program.core()?;
        let (left, rhs) = core_add(program, core, value, Scalar::Str)?;
        if !matches!(left.kind, ExprKind::Local(target) | ExprKind::Narrowed(target) if target == *local)
        {
            return None;
        }

        let mut parts = Vec::new();
        let mut pending = vec![rhs];
        while let Some(part) = pending.pop() {
            if let Some((left, right)) = core_add(program, core, part, Scalar::Str) {
                pending.extend([right, left]);
            } else if matches!(part.kind, ExprKind::Literal(Value::Str(_)))
                || matches!(part.kind, ExprKind::Local(read) | ExprKind::Narrowed(read) if read != *local)
            {
                // Locals hold independent values. The copy pass keeps an
                // earlier let independent even when it originally read this var.
                parts.push(part);
            } else {
                // Evaluate an alias or nontrivial expression as a single
                // RHS before appending. A block can write the target itself:
                // the append is then to what the target holds after it
                // (EXPR-18).
                return Some(vec![rhs]);
            }
        }
        Some(parts)
    }
}

/// A compound `+=` of a place that holds a `bytes`, which writes to the
/// place where it is.
pub struct BytesAppend<'s> {
    /// What is put after the place's octets. It is evaluated first, and the
    /// place is looked up then (EXPR-18).
    pub more: &'s Expr,
    /// Where the place holds a `bytes?`, the read of it, which fails for a
    /// null (ERR-12).
    pub nullable: Option<Location>,
}

/// `statement` as a [`BytesAppend`] (TYPE-1, EXPR-3), where it is one: its
/// place is a `var`, a `state`, a `cache`, a `var` parameter, or a part of
/// one. `None` where a null of the place returns a failure (ERR-5).
pub fn bytes_append<'s>(program: &Program, statement: &'s Stmt) -> Option<BytesAppend<'s>> {
    let (place, value) = match statement {
        Stmt::Assign {
            local,
            operator: Some(BinaryOperator::Add),
            value,
            ..
        } => (Err(*local), value),
        Stmt::AssignPlace {
            place,
            operator: Some(BinaryOperator::Add),
            value,
            ..
        } => (Ok(place), value),
        _ => return None,
    };
    // ERR-12: the sum is held as a `bytes?` where the place is one.
    let sum = match &value.kind {
        ExprKind::Widen(sum) => sum,
        _ => value,
    };
    let (left, more) = core_add(program, program.core()?, sum, Scalar::Bytes)?;
    let (read, nullable) = match &left.kind {
        ExprKind::NullRead { raise, .. } if *raise == Raise::Return => return None,
        ExprKind::NullRead { value, .. } => (&**value, Some(left.at)),
        // ERR-12: a test proves an immutable binding alone, and what is
        // appended can write this place. So the read of one is a `NullRead`,
        // which says where its null goes, and this one has no such place.
        ExprKind::Narrowed(_) => return None,
        _ => (left, None),
    };
    let same = match place {
        Ok(place) => place == read,
        Err(local) => read.local_read() == Some(local),
    };
    same.then_some(BytesAppend { more, nullable })
}

/// Whether the expression of a constant (UNIT-13) may make or read a
/// `bytes`, each of which is in one block while it is evaluated (TYPE-24,
/// conditions 3 and 5). It cannot where it has only literals, plain scalars
/// and calls of native functions of them. A constant that is only named has
/// its one value already.
pub fn constant_with_bytes(program: &Program, value: &Expr) -> bool {
    if matches!(value.kind, ExprKind::Constant { .. }) {
        return false;
    }
    let mut found = false;
    value.walk(&mut |part| {
        found |= match &part.kind {
            ExprKind::Literal(_) => false,
            // A body, and a default left out, may do more than their type says.
            ExprKind::Construct { .. } | ExprKind::Block { .. } => true,
            ExprKind::Call { callee, .. } => {
                callee.declaration().is_none_or(|(module, declaration)| {
                    !matches!(
                        program.modules[module].declarations[declaration].kind,
                        DeclarationKind::NativeCandidate(..) | DeclarationKind::NativeFunction(_)
                    )
                }) || holds_more(&part.ty)
            }
            _ => holds_more(&part.ty),
        };
    });
    found
}

/// True for any type but a scalar with no `bytes` in it and an enum.
fn holds_more(ty: &Type) -> bool {
    match ty {
        Type::Scalar(scalar) => matches!(scalar, Scalar::Bytes | Scalar::Any),
        Type::Named { kind, .. } => *kind != NamedKind::Enum,
        _ => true,
    }
}

/// Whether `value`, given to a `const` parameter, is a constant expression
/// that reads no parameter (FN-1).
pub fn reads_no_parameter(value: &Expr) -> bool {
    let mut constant = true;
    value.walk(&mut |part| {
        constant &= !matches!(
            part.kind,
            ExprKind::Local(_)
                | ExprKind::Narrowed(_)
                | ExprKind::GenericValue { .. }
                | ExprKind::EndpointOf(_)
        );
    });
    constant
}

/// Core's own `+` of two values of `scalar`, with its inputs in evaluation
/// order.
fn core_add<'a>(
    program: &Program,
    core: usize,
    value: &'a Expr,
    scalar: Scalar,
) -> Option<(&'a Expr, &'a Expr)> {
    let ExprKind::Call {
        callee,
        arguments,
        form: Form::Binary(BinaryOperator::Add),
        lifted: false,
        ..
    } = &value.kind
    else {
        return None;
    };
    let [left, right] = arguments.as_slice() else {
        return None;
    };
    let (module, declaration) = callee.declaration()?;
    let operand = Type::Scalar(scalar);
    (module == core
        && matches!(
            program.modules[module].declarations[declaration].kind,
            DeclarationKind::NativeCandidate(Role::Value, _)
        )
        && value.ty == operand
        && left.value.ty == operand
        && right.value.ty == operand)
        .then_some((&left.value, &right.value))
}
