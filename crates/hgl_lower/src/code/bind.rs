//! EXPR-3, FN-13. Decide how to bind a value after copy analysis.
//! Typed code that has yet to move to lowering uses the same decision.

use crate::calls::{changes_in_scope, may_fail};
use crate::copies::Copies;
use hgl_analyser::hir::{Expr, ExprKind, Local, LocalId};
use hgl_analyser::{DeclarationKind, NamedKind, Program, Scalar, Type};

/// How a let keeps its value (EXPR-3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Bind {
    /// Keep a value, including a snapshot of a place that may change.
    Own,
    /// Name an existing value that stays unchanged.
    Refer,
    /// CTRL-12. Iterate a snapshot of a collection the body can change.
    Copy,
}

/// Facts about local reads needed to bind a let. Reader variants can
/// introduce checked reads of otherwise ordinary inputs (ERR-15).
pub trait Reads {
    /// CTRL-10. Hooks lower the statements in each value arm. Other
    /// bodies keep theirs typed until their own statement slice.
    fn value_block(
        &self,
        statements: &[hgl_analyser::hir::Stmt],
        locals: &[hgl_analyser::hir::Local],
    ) -> super::Block {
        super::Block {
            statements: statements
                .iter()
                .map(|stmt| {
                    super::Statement::new(
                        crate::statement::statement_at(stmt, locals),
                        super::StatementKind::Typed(Box::new(stmt.clone())),
                    )
                })
                .collect(),
        }
    }

    /// Whether a typed read of a part and a typed construction get a plan beside
    /// them ([`super::Part`], [`super::Member`], [`super::Make`]). The bodies that
    /// lowering itself lowers do: a target that lowers one value in place writes
    /// these from the typed tree.
    fn plans_parts(&self) -> bool {
        false
    }

    /// FN-7. A call for effect, including an if arm's tail.
    fn effect(&self, _: &Expr) -> Option<super::StatementKind> {
        None
    }

    /// FN-7, CTRL-5. What an expression of a hook or a value function does that
    /// stays typed as a statement, an if arm's tail among them.
    fn effect_plan(&self, _: &Expr) -> Option<super::StatementKind> {
        None
    }

    /// CTRL-5. Whether an expression that stays typed as a statement leaves where its
    /// typed form always returns, whatever its plan does.
    fn exits_typed(&self) -> bool {
        false
    }

    /// TIME-1. An input read gives a new value.
    fn input(&self, local: LocalId) -> bool;

    /// TIME-7, ERR-15. Read of out or a converted input.
    fn checked(&self, local: LocalId) -> bool;

    /// EXPR-2. Include contextual reads when ordering fallible operations.
    fn may_fail_here(&self, value: &Expr) -> bool {
        if may_fail(value) {
            return true;
        }
        let mut checked = false;
        value.walk(&mut |part| {
            checked |= part.local_read().is_some_and(|local| self.checked(local));
        });
        checked
    }

    /// EXPR-7. An ordered read yields its own value.
    fn held_read(&self, program: &Program, locals: &[Local], base: &Expr, index: &Expr) -> bool {
        changes_in_scope(program, locals, base)
            || changes_in_scope(program, locals, index)
            || (self.may_fail_here(base) && self.may_fail_here(index))
    }

    /// EXPR-2. Whether an index of the place `place`, at any depth, may fail.
    fn indexed_may_fail(&self, place: &Expr) -> bool {
        match &place.kind {
            ExprKind::Index { base, index } => {
                self.may_fail_here(index) || self.indexed_may_fail(base)
            }
            ExprKind::Field { base, .. } | ExprKind::NullRead { value: base, .. } => {
                self.indexed_may_fail(base)
            }
            _ => false,
        }
    }

    /// Whether this names an existing value or a part of one (FN-13).
    fn refers(&self, program: &Program, locals: &[Local], value: &Expr) -> bool {
        match &value.kind {
            ExprKind::Local(local) | ExprKind::Narrowed(local) => !self.input(*local),
            ExprKind::Constant { .. } => true,
            ExprKind::Index { base, index } => {
                crate::wire::property(value).is_none()
                    && !self.held_read(program, locals, base, index)
                    && self.refers(program, locals, base)
            }
            ExprKind::Field { base, member } => {
                field_refers(&base.ty, *member) && self.refers(program, locals, base)
            }
            _ => false,
        }
    }

    /// EXPR-3, TYPE-8, TYPE-14. Boxing into any or any? makes a temporary.
    fn bind(
        &self,
        program: &Program,
        locals: &[Local],
        copies: &Copies,
        local: LocalId,
        ty: &Type,
        value: &Expr,
    ) -> Bind {
        let boxed = ty != &value.ty
            && (matches!(ty, Type::Scalar(Scalar::Any))
                || matches!(ty, Type::Nullable(inner) if **inner == Type::Scalar(Scalar::Any)));
        if by_value(program, ty)
            || copies.copied(local)
            || boxed
            || !self.refers(program, locals, value)
        {
            Bind::Own
        } else {
            Bind::Refer
        }
    }
}

/// Small values kept by value under the copy rule (FN-13, #151).
pub fn by_value(program: &Program, ty: &Type) -> bool {
    match ty {
        Type::Scalar(scalar) => !matches!(
            scalar,
            Scalar::Str | Scalar::Bytes | Scalar::ZonedDatetime | Scalar::Any
        ),
        Type::Named {
            module,
            declaration,
            ..
        } => match program.modules[*module].declarations[*declaration].kind {
            DeclarationKind::Enum => true,
            DeclarationKind::Struct => crate::copies::by_value(program, *module, *declaration),
            _ => false,
        },
        Type::Nullable(inner) => by_value(program, inner),
        _ => false,
    }
}

// TYPE-16. A computed delta property cannot be borrowed.
fn field_refers(base: &Type, member: usize) -> bool {
    match base {
        Type::Named {
            kind: NamedKind::Struct,
            ..
        } => true,
        Type::Delta(of) => match &**of {
            Type::List { .. } => member == 2,
            Type::Tuple(_) => member == 0,
            Type::Set(_) | Type::Dict { .. } | Type::Nullable(_) => true,
            Type::Atomic(inner) if matches!(&**inner, Type::Nullable(_)) => true,
            Type::Named {
                kind: NamedKind::Struct,
                ..
            } => true,
            _ => false,
        },
        _ => false,
    }
}
