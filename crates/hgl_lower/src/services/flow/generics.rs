//! Known generic arguments active while walking a declared body of an unmade
//! adaptor or graph (`SVC-23`, `SVC-39`, `EXPR-7`). Part of [`super`].

use std::borrow::Cow;

use hgl_analyser::hir::{
    BinaryOperator, Expr, ExprKind, NodeMut, Stmt, UnaryOperator, Value, ValueCategory,
    walk_statement_nodes_mut,
};
use hgl_analyser::{Argument as GenericArgument, Constant, ConstantValue, Detail, Program, Type};
use hgl_diagnostics::Location;

use super::Id;

/// Known generic value and type substitutions for a declared body that has no
/// monomorphised instance. Stored in declaration order so cache keys are
/// deterministic without requiring `Ord` on [`Location`].
#[derive(Debug, Clone, Default)]
pub(super) struct Generics {
    /// Known concrete constant values, keyed by the generic parameter's
    /// declaration location.
    values: Vec<(Location, ConstantValue)>,
    /// Known concrete types, keyed by the generic parameter's declaration
    /// location.
    types: Vec<(Location, Type)>,
}

impl Generics {
    /// Builds the known generic substitutions for `declaration` called or bound
    /// with `arguments`, resolving any references to the caller's `outer`
    /// generic parameters.
    pub(super) fn of(
        program: &Program,
        declaration: Id,
        arguments: &[GenericArgument],
        outer: &Generics,
    ) -> Generics {
        let Some(Detail::Callable(signature)) =
            program.modules[declaration.0].details.get(declaration.1)
        else {
            return Generics::default();
        };
        let mut found = Generics::default();
        for (parameter, argument) in signature.generics.iter().zip(arguments) {
            match argument {
                GenericArgument::Constant(constant) => {
                    if let Some(value) = outer.resolve_constant(&constant.value) {
                        found.values.push((parameter.at, value));
                    }
                }
                GenericArgument::Type(ty) => {
                    let resolved = outer.resolve_type(ty).into_owned();
                    if !matches!(
                        resolved,
                        Type::Parameter { .. } | Type::Unknown | Type::PackMember { .. }
                    ) {
                        found.types.push((parameter.at, resolved));
                    }
                }
                GenericArgument::NoResult => {}
            }
        }
        found
    }

    /// Drops every known generic substitution, used when recursion passes
    /// [`super::KNOWN_DEPTH`].
    pub(super) fn clear(&mut self) {
        self.values.clear();
        self.types.clear();
    }

    /// True where no generic parameter has a known substitution.
    pub(super) fn is_empty(&self) -> bool {
        self.values.is_empty() && self.types.is_empty()
    }

    fn value(&self, at: Location) -> Option<&ConstantValue> {
        self.values
            .iter()
            .find_map(|(declared, value)| (*declared == at).then_some(value))
    }

    fn ty(&self, at: Location) -> Option<&Type> {
        self.types
            .iter()
            .find_map(|(declared, ty)| (*declared == at).then_some(ty))
    }

    /// Deterministic cache key for [`super::Key`].
    pub(super) fn key(&self, program: &Program) -> Vec<(Location, String)> {
        let values = self
            .values
            .iter()
            .map(|(at, value)| (*at, format!("v:{value:?}")));
        let types = self.types.iter().map(|(at, ty)| {
            let text =
                crate::canonical::canonical(program, ty).unwrap_or_else(|| format!("{ty:?}"));
            (*at, format!("t:{text}"))
        });
        values.chain(types).collect()
    }

    /// Resolves `value` to a concrete constant when every generic parameter it
    /// mentions is known in `self`.
    pub(super) fn resolve_constant(&self, value: &ConstantValue) -> Option<ConstantValue> {
        match value {
            ConstantValue::Int(_)
            | ConstantValue::Float(_)
            | ConstantValue::Bool(_)
            | ConstantValue::Str(_)
            | ConstantValue::Null
            | ConstantValue::Duration(_)
            | ConstantValue::Tenor(_)
            | ConstantValue::Temporal(_)
            | ConstantValue::Member(_) => Some(value.clone()),
            ConstantValue::List(items) => {
                let items: Option<Vec<_>> = items
                    .iter()
                    .map(|item| self.resolve_constant(item))
                    .collect();
                Some(ConstantValue::List(items?))
            }
            ConstantValue::Tuple(items) => {
                let items: Option<Vec<_>> = items
                    .iter()
                    .map(|item| self.resolve_constant(item))
                    .collect();
                Some(ConstantValue::Tuple(items?))
            }
            ConstantValue::Parameter { at, .. } => self.value(*at).cloned(),
            ConstantValue::Unary(operator, inner) => {
                fold_unary(*operator, self.resolve_constant(inner)?)
            }
            ConstantValue::Binary(operator, left, right) => fold_binary(
                *operator,
                self.resolve_constant(left)?,
                self.resolve_constant(right)?,
            ),
            ConstantValue::RangeLength(lower, upper) => {
                let (ConstantValue::Int(lower), ConstantValue::Int(upper)) =
                    (self.resolve_constant(lower)?, self.resolve_constant(upper)?)
                else {
                    return None;
                };
                let length = if lower < upper {
                    i64::try_from(lower.abs_diff(upper)).ok()?
                } else {
                    0
                };
                Some(ConstantValue::Int(length))
            }
            _ => None,
        }
    }

    /// Resolves top-level generic type parameters and fixed-list sizes in `ty`.
    pub(super) fn resolve_type<'t>(&'t self, ty: &'t Type) -> Cow<'t, Type> {
        if self.is_empty() {
            return Cow::Borrowed(ty);
        }
        match ty {
            Type::Parameter { at, .. } => match self.ty(*at) {
                Some(resolved) => Cow::Borrowed(resolved),
                None => Cow::Borrowed(ty),
            },
            Type::List {
                element,
                size: Some(size),
            } => match self.resolve_constant(&size.value) {
                Some(value) => Cow::Owned(Type::List {
                    element: element.clone(),
                    size: Some(Constant {
                        value,
                        ..size.clone()
                    }),
                }),
                None => Cow::Borrowed(ty),
            },
            _ => Cow::Borrowed(ty),
        }
    }

    /// Replaces any [`ExprKind::GenericValue`] in `expr` whose parameter has a
    /// known value in `self` so constant evaluation can fold it.
    pub(super) fn substitute_expr<'e>(&self, program: &Program, expr: &'e Expr) -> Cow<'e, Expr> {
        if self.values.is_empty() {
            return Cow::Borrowed(expr);
        }
        let mut mentions = false;
        expr.walk(&mut |part| {
            if let ExprKind::GenericValue { at, .. } = &part.kind {
                mentions |= self.value(*at).is_some();
            }
        });
        if !mentions {
            return Cow::Borrowed(expr);
        }
        // `walk_statement_nodes_mut` is the public mutable HIR walker in
        // `hgl_analyser::hir`; wrap `expr` in a temporary `Stmt::Expr`.
        let mut statements = [Stmt::Expr(expr.clone())];
        walk_statement_nodes_mut(&mut statements, &mut |node| {
            let NodeMut::Expression(part) = node else {
                return;
            };
            if let ExprKind::GenericValue { at, .. } = &part.kind
                && let Some(value) = self.value(*at)
                && let Some(kind) = constant_expr_kind(program, value, &part.ty, part.at)
            {
                part.kind = kind;
            }
        });
        let [Stmt::Expr(owned)] = statements else {
            unreachable!("single Stmt::Expr wrapper");
        };
        Cow::Owned(owned)
    }
}

/// Folds a unary constant operator over a resolved operand using HGL's
/// arithmetic rules (NUM-1, NUM-2).
fn fold_unary(operator: UnaryOperator, operand: ConstantValue) -> Option<ConstantValue> {
    match (operator, operand) {
        (UnaryOperator::Negate, ConstantValue::Int(value)) => {
            hgl_value_rules::negate(value).ok().map(ConstantValue::Int)
        }
        (UnaryOperator::Negate, ConstantValue::Float(value)) => Some(ConstantValue::Float(-value)),
        (UnaryOperator::Not, ConstantValue::Bool(value)) => Some(ConstantValue::Bool(!value)),
        _ => None,
    }
}

/// Folds a binary constant operator over two resolved operands using HGL's
/// arithmetic rules (NUM-1, NUM-2, NUM-3, NUM-12).
fn fold_binary(
    operator: BinaryOperator,
    left: ConstantValue,
    right: ConstantValue,
) -> Option<ConstantValue> {
    let finite_or_inf = |value: f64| (!value.is_nan()).then_some(ConstantValue::Float(value));
    match (operator, left, right) {
        (BinaryOperator::Add, ConstantValue::Int(a), ConstantValue::Int(b)) => {
            hgl_value_rules::add(a, b).ok().map(ConstantValue::Int)
        }
        (BinaryOperator::Subtract, ConstantValue::Int(a), ConstantValue::Int(b)) => {
            hgl_value_rules::subtract(a, b).ok().map(ConstantValue::Int)
        }
        (BinaryOperator::Multiply, ConstantValue::Int(a), ConstantValue::Int(b)) => {
            hgl_value_rules::multiply(a, b).ok().map(ConstantValue::Int)
        }
        (BinaryOperator::Divide, ConstantValue::Int(a), ConstantValue::Int(b)) => {
            finite_or_inf(hgl_value_rules::divide(a, b))
        }
        (BinaryOperator::FloorDivide, ConstantValue::Int(a), ConstantValue::Int(b)) => {
            hgl_value_rules::floor_divide(a, b)
                .ok()
                .map(ConstantValue::Int)
        }
        (BinaryOperator::Modulo, ConstantValue::Int(a), ConstantValue::Int(b)) => {
            hgl_value_rules::modulo(a, b).ok().map(ConstantValue::Int)
        }
        (BinaryOperator::Add, ConstantValue::Float(a), ConstantValue::Float(b)) => {
            finite_or_inf(a + b)
        }
        (BinaryOperator::Subtract, ConstantValue::Float(a), ConstantValue::Float(b)) => {
            finite_or_inf(a - b)
        }
        (BinaryOperator::Multiply, ConstantValue::Float(a), ConstantValue::Float(b)) => {
            finite_or_inf(a * b)
        }
        (BinaryOperator::Divide, ConstantValue::Float(a), ConstantValue::Float(b)) => {
            finite_or_inf(a / b)
        }
        (BinaryOperator::FloorDivide, ConstantValue::Float(a), ConstantValue::Float(b)) => {
            finite_or_inf(hgl_value_rules::floor_divide_f64(a, b))
        }
        (BinaryOperator::Modulo, ConstantValue::Float(a), ConstantValue::Float(b)) => {
            finite_or_inf(hgl_value_rules::modulo_f64(a, b))
        }
        (BinaryOperator::Equal, ConstantValue::Int(a), ConstantValue::Int(b)) => {
            Some(ConstantValue::Bool(a == b))
        }
        (BinaryOperator::NotEqual, ConstantValue::Int(a), ConstantValue::Int(b)) => {
            Some(ConstantValue::Bool(a != b))
        }
        (BinaryOperator::Less, ConstantValue::Int(a), ConstantValue::Int(b)) => {
            Some(ConstantValue::Bool(a < b))
        }
        (BinaryOperator::LessEqual, ConstantValue::Int(a), ConstantValue::Int(b)) => {
            Some(ConstantValue::Bool(a <= b))
        }
        (BinaryOperator::Greater, ConstantValue::Int(a), ConstantValue::Int(b)) => {
            Some(ConstantValue::Bool(a > b))
        }
        (BinaryOperator::GreaterEqual, ConstantValue::Int(a), ConstantValue::Int(b)) => {
            Some(ConstantValue::Bool(a >= b))
        }
        (BinaryOperator::Equal, ConstantValue::Bool(a), ConstantValue::Bool(b)) => {
            Some(ConstantValue::Bool(a == b))
        }
        (BinaryOperator::NotEqual, ConstantValue::Bool(a), ConstantValue::Bool(b)) => {
            Some(ConstantValue::Bool(a != b))
        }
        (BinaryOperator::And, ConstantValue::Bool(a), ConstantValue::Bool(b)) => {
            Some(ConstantValue::Bool(a && b))
        }
        (BinaryOperator::Or, ConstantValue::Bool(a), ConstantValue::Bool(b)) => {
            Some(ConstantValue::Bool(a || b))
        }
        _ => None,
    }
}

/// Converts a concrete [`ConstantValue`] into the HIR [`ExprKind`] that
/// constant evaluation reads.
fn constant_expr_kind(
    program: &Program,
    value: &ConstantValue,
    ty: &Type,
    at: Location,
) -> Option<ExprKind> {
    match value {
        ConstantValue::Int(v) => Some(ExprKind::Literal(Value::Int(*v))),
        ConstantValue::Float(v) => Some(ExprKind::Literal(Value::Float(*v))),
        ConstantValue::Bool(v) => Some(ExprKind::Literal(Value::Bool(*v))),
        ConstantValue::Str(v) => Some(ExprKind::Literal(Value::Str(v.clone()))),
        ConstantValue::Null => Some(ExprKind::Literal(Value::Null)),
        ConstantValue::Duration(v) => Some(ExprKind::Literal(Value::Duration(*v))),
        ConstantValue::Tenor(v) => Some(ExprKind::Literal(Value::Tenor(*v))),
        ConstantValue::Temporal(v) => Some(ExprKind::Literal(Value::Temporal(v.clone()))),
        ConstantValue::Member(named) => {
            let (module, declaration) = named.of.as_ref()?.declared;
            let Detail::Enum(read) = program.modules.get(module)?.details.get(declaration)? else {
                return None;
            };
            let member = read
                .members
                .iter()
                .position(|member| member.name == named.name)?;
            Some(ExprKind::EnumMember {
                module,
                declaration,
                member,
            })
        }
        ConstantValue::List(items) => {
            let element = match ty {
                Type::List { element, .. } => element.as_ref(),
                _ => &Type::Unknown,
            };
            let entries = items
                .iter()
                .map(|item| {
                    Some(Expr {
                        kind: constant_expr_kind(program, item, element, at)?,
                        ty: element.clone(),
                        at,
                        category: ValueCategory::Value,
                        widened: false,
                    })
                })
                .collect::<Option<Vec<_>>>()?;
            Some(ExprKind::Sequence(entries))
        }
        ConstantValue::Tuple(items) => {
            let parts = match ty {
                Type::Tuple(parts) => parts.as_slice(),
                _ => &[],
            };
            let entries = items
                .iter()
                .enumerate()
                .map(|(index, item)| {
                    let part_ty = parts.get(index).cloned().unwrap_or(Type::Unknown);
                    Some(Expr {
                        kind: constant_expr_kind(program, item, &part_ty, at)?,
                        ty: part_ty,
                        at,
                        category: ValueCategory::Value,
                        widened: false,
                    })
                })
                .collect::<Option<Vec<_>>>()?;
            Some(ExprKind::Tuple(entries))
        }
        _ => None,
    }
}
