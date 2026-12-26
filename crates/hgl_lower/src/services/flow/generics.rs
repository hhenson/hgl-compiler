//! Known generic arguments active while walking a declared body of an unmade
//! adaptor or graph (`SVC-23`, `SVC-39`, `EXPR-7`). Part of [`super`].

use std::borrow::Cow;

use hgl_analyser::hir::{
    Expr, ExprKind, NodeMut, Stmt, Value, ValueCategory, walk_statement_nodes_mut,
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

    /// Resolves a known value using the analyser's constant rules (EXPR-6, GEN-8).
    pub(super) fn resolve_constant(&self, value: &ConstantValue) -> Option<ConstantValue> {
        value.known_after_substitution(&|at| self.value(at).cloned())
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
            {
                // EXPR-7: the constant reader needs the concrete aggregate type.
                let ty = self.resolve_type(&part.ty);
                if let Some(kind) = constant_expr_kind(program, value, &ty, part.at) {
                    part.ty = ty.into_owned();
                    part.kind = kind;
                }
            }
        });
        let [Stmt::Expr(owned)] = statements else {
            unreachable!("single Stmt::Expr wrapper");
        };
        Cow::Owned(owned)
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

#[cfg(test)]
mod tests {
    use super::*;
    use hgl_analyser::Scalar;
    use hgl_source::{SourceMap, Span};

    /// GEN-8, EXPR-7, NUM-2, OPS-1 and OPS-2: a forwarded generic
    /// argument uses the same operations as a written constant.
    #[test]
    fn forwarded_constants_use_the_analyser_operations() {
        use ConstantValue as V;
        use hgl_analyser::hir::BinaryOperator as Op;

        let mut sources = SourceMap::new();
        let file = sources.add("m.hgl", "K").unwrap();
        let at = Location::new(file, Span::new(0, 1));
        let parameter = || {
            Box::new(V::Parameter {
                name: "K".into(),
                at,
            })
        };
        for (given, operator, right, expected) in [
            (
                V::Str("on".into()),
                Op::Equal,
                V::Str("on".into()),
                V::Bool(true),
            ),
            (
                V::Str("on".into()),
                Op::Less,
                V::Str("up".into()),
                V::Bool(true),
            ),
            (
                V::Str("on".into()),
                Op::Add,
                V::Str("_v2".into()),
                V::Str("on_v2".into()),
            ),
            (V::Float(0.5), Op::Greater, V::Float(0.0), V::Bool(true)),
            (V::Int(1), Op::Add, V::Float(0.5), V::Float(1.5)),
            (V::Duration(1), Op::Greater, V::Duration(0), V::Bool(true)),
            (V::Duration(1), Op::Add, V::Duration(2), V::Duration(3)),
        ] {
            let generics = Generics {
                values: vec![(at, given)],
                types: Vec::new(),
            };
            let forwarded = V::Binary(operator, parameter(), Box::new(right));
            let value = generics
                .resolve_constant(&forwarded)
                .expect("known constant");
            assert_eq!(value.same(&expected), Some(true), "{value:?}");
        }
        for given in [
            V::List(vec![V::Bool(true), V::Bool(false)]),
            V::Tuple(vec![V::Bool(true), V::Bool(false)]),
        ] {
            let generics = Generics {
                values: vec![(at, given)],
                types: Vec::new(),
            };
            let forwarded = V::Entry(parameter(), Box::new(V::Int(0)));
            assert!(matches!(
                generics.resolve_constant(&forwarded),
                Some(V::Bool(true))
            ));
        }
    }

    /// EXPR-7, GEN-13: a generic value's type argument determines how the
    /// constant reader reads the aggregate before indexing it.
    #[test]
    fn a_generic_typed_aggregate_keeps_its_concrete_type() {
        let mut sources = SourceMap::new();
        let file = sources.add("m.hgl", "T XS").unwrap();
        let type_at = Location::new(file, Span::new(0, 1));
        let value_at = Location::new(file, Span::new(2, 4));
        let boolean = Type::Scalar(Scalar::Bool);
        let expr = |kind, ty| Expr {
            kind,
            ty,
            at: value_at,
            category: ValueCategory::Value,
            widened: false,
        };
        let index = expr(
            ExprKind::Index {
                base: Box::new(expr(
                    ExprKind::GenericValue {
                        name: "XS".into(),
                        at: value_at,
                    },
                    Type::Parameter {
                        name: "T".into(),
                        at: type_at,
                    },
                )),
                index: Box::new(expr(
                    ExprKind::Literal(Value::Int(0)),
                    Type::Scalar(Scalar::I64),
                )),
            },
            boolean.clone(),
        );
        let program = Program::default();

        for (ty, value) in [
            (
                Type::List {
                    element: Box::new(boolean.clone()),
                    size: None,
                },
                ConstantValue::List(vec![ConstantValue::Bool(true)]),
            ),
            (
                Type::Tuple(vec![boolean.clone(), boolean]),
                ConstantValue::Tuple(vec![ConstantValue::Bool(true), ConstantValue::Bool(false)]),
            ),
        ] {
            let generics = Generics {
                values: vec![(value_at, value)],
                types: vec![(type_at, ty)],
            };
            let substituted = generics.substitute_expr(&program, &index);
            assert!(matches!(
                program
                    .known_value(&substituted, &[])
                    .map(|value| value.kind),
                Some(ExprKind::Literal(Value::Bool(true)))
            ));
        }
    }
}
