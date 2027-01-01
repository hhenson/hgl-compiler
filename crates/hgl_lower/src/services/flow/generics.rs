//! Known generic arguments active while walking a declared body of an unmade
//! adaptor or graph (`SVC-23`, `SVC-39`, `EXPR-7`). Part of [`super`].

use hgl_analyser::ConstantTypes;
use std::borrow::Cow;

use hgl_analyser::hir::{
    Expr, ExprKind, NodeMut, Stmt, Value, ValueCategory, walk_statement_nodes_mut,
};
use hgl_analyser::{
    Argument as GenericArgument, Constant, ConstantValue, Detail, Program, Type, substitute_within,
};
use hgl_diagnostics::Location;

use super::Id;

/// Known generic value and type substitutions for a declared body that has no
/// monomorphised instance. Stored in declaration order so cache keys are
/// deterministic without requiring `Ord` on [`Location`].
#[derive(Debug, Clone, Default)]
pub(super) struct Generics {
    /// Known arguments keyed by the generic parameter's declaration location.
    arguments: Vec<(Location, GenericArgument)>,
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
                        found.arguments.push((
                            parameter.at,
                            GenericArgument::Constant(Constant {
                                text: constant.text.clone(),
                                value,
                            }),
                        ));
                    }
                }
                GenericArgument::Type(ty) => {
                    let resolved = outer.resolve_type(ty).into_owned();
                    if !matches!(
                        resolved,
                        Type::Parameter { .. }
                            | Type::Unknown
                            | Type::Hole
                            | Type::PackMember { .. }
                    ) {
                        found
                            .arguments
                            .push((parameter.at, GenericArgument::Type(resolved)));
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
        self.arguments.clear();
    }

    /// True where no generic parameter has a known substitution.
    pub(super) fn is_empty(&self) -> bool {
        self.arguments.is_empty()
    }

    fn value(&self, at: Location) -> Option<&ConstantValue> {
        self.arguments
            .iter()
            .find_map(|(declared, argument)| match argument {
                GenericArgument::Constant(constant) if *declared == at => Some(&constant.value),
                _ => None,
            })
    }

    /// Deterministic cache key for [`super::Key`].
    pub(super) fn key(&self, program: &Program) -> Vec<(Location, String)> {
        self.arguments
            .iter()
            .filter_map(|(at, argument)| {
                let text = match argument {
                    GenericArgument::Constant(constant) => format!("v:{:?}", constant.value),
                    GenericArgument::Type(ty) => {
                        let text = crate::canonical::canonical(program, ty)
                            .unwrap_or_else(|| format!("{ty:?}"));
                        format!("t:{text}")
                    }
                    GenericArgument::NoResult => return None,
                };
                Some((*at, text))
            })
            .collect()
    }

    /// Resolves a known value using the analyser's constant rules (EXPR-6, GEN-8).
    pub(super) fn resolve_constant(&self, value: &ConstantValue) -> Option<ConstantValue> {
        value.known_after_substitution(&|at| self.value(at).cloned())
    }

    /// Substitutes known generic types and fixed extents throughout `ty` (GEN-2).
    pub(super) fn resolve_type<'t>(&self, ty: &'t Type) -> Cow<'t, Type> {
        if self.is_empty() || matches!(ty, Type::Scalar(_) | Type::Unknown | Type::Hole) {
            return Cow::Borrowed(ty);
        }
        let bindings: Vec<_> = self
            .arguments
            .iter()
            .map(|(at, argument)| (*at, argument))
            .collect();
        Cow::Owned(substitute_within(ty, &bindings))
    }

    /// Replaces any [`ExprKind::GenericValue`] in `expr` whose parameter has a
    /// known value in `self` so constant evaluation can fold it.
    pub(super) fn substitute_expr<'e>(&self, program: &Program, expr: &'e Expr) -> Cow<'e, Expr> {
        if self.is_empty() {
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
                if let Some(value) = constant_expr(program, value, ty.into_owned(), part.at) {
                    part.kind = value.kind;
                    part.ty = value.ty;
                }
            }
        });
        let [Stmt::Expr(owned)] = statements else {
            unreachable!("single Stmt::Expr wrapper");
        };
        Cow::Owned(owned)
    }
}

/// Converts a known constant to the typed HIR read by constant evaluation.
fn constant_expr(
    program: &Program,
    value: &ConstantValue,
    mut ty: Type,
    at: Location,
) -> Option<Expr> {
    if matches!(
        ty,
        Type::Unknown | Type::Hole | Type::Parameter { .. } | Type::PackMember { .. }
    ) {
        ty = value.inferred_type(program).unwrap_or_else(|| match value {
            ConstantValue::List(_) => Type::List {
                element: Box::new(Type::Unknown),
                size: None,
            },
            ConstantValue::Tuple(items) => Type::Tuple(vec![Type::Unknown; items.len()]),
            _ => ty,
        });
    }
    // A present aggregate has a payload the constant reader can project.
    if matches!(
        value,
        ConstantValue::List(_)
            | ConstantValue::Tuple(_)
            | ConstantValue::StringSet(_)
            | ConstantValue::Set(_, _)
            | ConstantValue::Dict(_, _)
    ) && let Type::Nullable(payload) = ty
    {
        ty = *payload;
    }
    let kind = constant_expr_kind(program, value, &ty, at)?;
    Some(Expr {
        kind,
        ty,
        at,
        category: ValueCategory::Value,
        widened: false,
    })
}

fn constant_expr_kind(
    program: &Program,
    value: &ConstantValue,
    ty: &Type,
    at: Location,
) -> Option<ExprKind> {
    match value {
        // TYPE-8, GEN-5k: preserve the payload type on a generic read.
        ConstantValue::Boxed(..) if matches!(ty, Type::Nullable(_)) => {
            let inner = constant_expr(program, value, Type::Scalar(hgl_analyser::Scalar::Any), at)?;
            Some(ExprKind::NullableValue(Box::new(inner)))
        }
        ConstantValue::Boxed(payload, value, _) => {
            let inner = Expr {
                kind: constant_expr_kind(program, value, payload, at)?,
                ty: (**payload).clone(),
                at,
                category: ValueCategory::Value,
                widened: false,
            };
            Some(ExprKind::Widen(Box::new(inner)))
        }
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
                .map(|item| constant_expr(program, item, element.clone(), at))
                .collect::<Option<Vec<_>>>()?;
            Some(ExprKind::Sequence(entries))
        }
        ConstantValue::StringSet(_) | ConstantValue::Set(..) | ConstantValue::Dict(..) => {
            let part =
                |value: &ConstantValue, ty: &Type| constant_expr(program, value, ty.clone(), at);
            value.collection(ty, Some(&Type::Unknown), &part)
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
                    constant_expr(program, item, part_ty, at)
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
    use hgl_analyser::ConstInputs;
    use hgl_analyser::Scalar;
    use hgl_source::{SourceMap, Span};

    fn argument(value: ConstantValue) -> GenericArgument {
        GenericArgument::Constant(Constant {
            text: String::new(),
            value,
        })
    }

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
                arguments: vec![(at, argument(given))],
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
                arguments: vec![(at, argument(given))],
            };
            let forwarded = V::Entry(parameter(), Box::new(V::Int(0)), Default::default());
            assert!(matches!(
                generics.resolve_constant(&forwarded),
                Some(V::Bool(true))
            ));
        }
    }

    /// EXPR-9, FN-8: a set of strings is an expression too, the empty one
    /// among them, as any other set and a dictionary are.
    #[test]
    fn a_set_or_a_dictionary_is_an_expression_of_its_parts() {
        use ConstantValue as V;
        let mut sources = SourceMap::new();
        let file = sources.add("m.hgl", "S").unwrap();
        let at = Location::new(file, Span::new(0, 1));
        let program = Program::default();
        let string = || Type::Scalar(Scalar::Str);
        let whole = || Type::Scalar(Scalar::I64);
        let set = |element| Type::Set(Box::new(element));
        let names =
            |names: &[&str]| V::StringSet(names.iter().map(|name| (*name).into()).collect());
        let entry = V::Tuple(vec![V::Str("a".into()), V::Int(1)]);
        let dictionary = Type::Dict {
            key: Box::new(string()),
            value: Box::new(whole()),
        };
        for (value, ty, parts) in [
            (names(&["a", "b"]), set(string()), vec![string(), string()]),
            (names(&[]), set(string()), vec![]),
            (names(&["a"]), Type::Unknown, vec![string()]),
            (
                names(&["a"]),
                Type::Nullable(Box::new(set(string()))),
                vec![string()],
            ),
            (
                V::set(vec![V::Int(1)], vec![at]),
                set(whole()),
                vec![whole()],
            ),
            (
                V::dictionary(vec![entry], vec![at]),
                dictionary,
                vec![string(), whole()],
            ),
        ] {
            let made = constant_expr(&program, &value, ty, at).expect("an expression");
            assert!(
                !matches!(made.ty, Type::Unknown | Type::Hole | Type::Nullable(_)),
                "{made:?}"
            );
            let held: Vec<Type> = match made.kind {
                ExprKind::Sequence(members) => members.into_iter().map(|part| part.ty).collect(),
                ExprKind::Pairs(entries) => entries
                    .into_iter()
                    .flat_map(|(key, value)| [key.ty, value.ty])
                    .collect(),
                other => panic!("no collection: {other:?}"),
            };
            assert_eq!(held, parts, "{value:?}");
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
        let parameter = Type::Parameter {
            name: "T".into(),
            at: type_at,
        };
        let list = |element| Type::List {
            element: Box::new(element),
            size: None,
        };
        let yes = || ConstantValue::Bool(true);
        let booleans = || ConstantValue::List(vec![yes()]);
        let string = Type::Scalar(Scalar::Str);
        let program = Program::default();
        let outer = Generics {
            arguments: vec![(type_at, GenericArgument::Type(list(boolean.clone())))],
        };
        let forwarded = list(Type::Nullable(Box::new(parameter.clone())));
        assert_eq!(
            outer.resolve_type(&forwarded).into_owned(),
            list(Type::Nullable(Box::new(list(boolean.clone())))),
        );
        for (declared, given_type, value, positions, result, expected) in [
            (
                parameter.clone(),
                list(boolean.clone()),
                booleans(),
                &[0][..],
                boolean.clone(),
                yes(),
            ),
            (
                parameter.clone(),
                Type::Tuple(vec![boolean.clone()]),
                ConstantValue::Tuple(vec![yes()]),
                &[0][..],
                boolean.clone(),
                yes(),
            ),
            (
                list(parameter.clone()),
                list(boolean.clone()),
                ConstantValue::List(vec![booleans()]),
                &[0, 0][..],
                boolean.clone(),
                yes(),
            ),
            (
                Type::Tuple(vec![Type::Nullable(Box::new(parameter)), boolean.clone()]),
                list(boolean.clone()),
                ConstantValue::Tuple(vec![booleans(), yes()]),
                &[1][..],
                boolean.clone(),
                yes(),
            ),
            (
                Type::Unknown,
                Type::Unknown,
                booleans(),
                &[0][..],
                boolean.clone(),
                yes(),
            ),
            (
                Type::Unknown,
                Type::Unknown,
                ConstantValue::Tuple(vec![booleans(), yes()]),
                &[1][..],
                boolean,
                yes(),
            ),
            (
                Type::Unknown,
                Type::Unknown,
                ConstantValue::Str("on".into()),
                &[0][..],
                string,
                ConstantValue::Str("o".into()),
            ),
        ] {
            let generics = Generics {
                arguments: vec![
                    (value_at, argument(value)),
                    (type_at, GenericArgument::Type(given_type)),
                ],
            };
            let mut indexed = expr(
                ExprKind::GenericValue {
                    name: "XS".into(),
                    at: value_at,
                },
                declared,
            );
            for (step, &position) in positions.iter().enumerate() {
                let ty = if step + 1 == positions.len() {
                    result.clone()
                } else {
                    Type::Unknown
                };
                indexed = expr(
                    ExprKind::Index {
                        base: Box::new(indexed),
                        index: Box::new(expr(
                            ExprKind::Literal(Value::Int(position)),
                            Type::Scalar(Scalar::I64),
                        )),
                    },
                    ty,
                );
            }
            let substituted = generics.substitute_expr(&program, &indexed);
            let known = program
                .known_value(&substituted, &[])
                .expect("known projection");
            let ExprKind::Literal(value) = known.kind else {
                panic!("expected a literal, got {:?}", known.kind);
            };
            assert_eq!(ConstantValue::from(value).same(&expected), Some(true));
        }
    }
}
