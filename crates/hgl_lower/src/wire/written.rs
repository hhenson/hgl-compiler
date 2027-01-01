//! Lift a form that core or the language calls over connections where the
//! source writes no call: an enum's constructor (TYPE-7), a set or a
//! dictionary written out that is core's `make_set_` or `make_dict_`
//! (EXPR-33), and an element of a `str`, a `bytes` or a window, which have
//! no child to select (GEN-21a, condition 7). Each is lowered as the lifted call of a value function whose
//! body is the form and whose parameters are its parts. "Lifted, a pair is
//! supplied ... where its key and its value would each be as arguments of
//! their own", so a pair is two of them (FN-11).

use hgl_analyser::hir::{
    AnonymousFunction, AnonymousSpecialization, Argument, Body, Callee, Expr, ExprKind, Form,
    Local, Stmt, Value, ValueCategory,
};
use hgl_analyser::{FunctionParameter, FunctionType, LocalKind, Scalar, Type};

use super::{Builder, Operand, Unwritten};

/// The parameters of the value function, one for each part that is given
/// when the node is made or by a connection.
#[derive(Default)]
struct Parts<'e> {
    locals: Vec<Local>,
    /// A stand-in for each of `given`, with its type and its place.
    arguments: Vec<Argument>,
    /// The parts themselves. A copy of each would copy what it holds once
    /// for each form around it.
    given: Vec<&'e Expr>,
}

impl<'e> Parts<'e> {
    /// `value` as the function's body reads it: the parameter of type `ty`
    /// that takes it, or the literal it is.
    fn part(&mut self, value: &'e Expr, ty: &Type) -> Expr {
        if matches!(
            value.kind,
            ExprKind::Literal(
                Value::Null | Value::Int(_) | Value::Float(_) | Value::Bool(_) | Value::Str(_)
            )
        ) {
            return value.clone();
        }
        let index = self.locals.len();
        self.locals.push(Local {
            name: format!("part_{index}"),
            at: value.at,
            kind: LocalKind::Parameter,
            ty: ty.clone(),
            category: ValueCategory::Value,
            holds: None,
        });
        self.arguments.push(Argument {
            parameter: Some(index),
            pack: None,
            value: Expr {
                kind: ExprKind::Literal(Value::Null),
                ty: value.ty.clone(),
                ..*value
            },
        });
        self.given.push(value);
        Expr {
            kind: ExprKind::Local(index),
            ty: ty.clone(),
            at: value.at,
            category: ValueCategory::Value,
            widened: false,
        }
    }
}

impl Builder<'_, '_> {
    /// The lifted call that `value`, a connection, is. `None` for a form
    /// that is no such call: a tuple, a list, a struct, and a dictionary
    /// whose keys are all ordinary make no node (TYPE-5, EXPR-8, EXPR-9).
    pub(super) fn lift_written(&mut self, value: &Expr) -> Option<Result<Operand, Unwritten>> {
        let mut parts = Parts::default();
        let kind = match (&value.kind, &value.ty) {
            (
                ExprKind::EnumFrom {
                    module,
                    declaration,
                    value: from,
                },
                _,
            ) => ExprKind::EnumFrom {
                module: *module,
                declaration: *declaration,
                value: Box::new(parts.part(from, &from.ty)),
            },
            (ExprKind::Index { base, index }, _) => {
                let base_ty = match base.ty.omission_removed() {
                    Type::Scalar(Scalar::Str | Scalar::Bytes) => base.ty.clone(),
                    // TYPE-11, FN-11: a window is given as its list, once it
                    // is all valid.
                    Type::RollingWindow { value, .. } => Type::List {
                        element: value.clone(),
                        size: None,
                    },
                    _ => return None,
                };
                ExprKind::Index {
                    base: Box::new(parts.part(base, &base_ty)),
                    index: Box::new(parts.part(index, &index.ty)),
                }
            }
            (ExprKind::Sequence(entries), Type::Set(element)) => ExprKind::Sequence(
                entries
                    .iter()
                    .map(|entry| parts.part(entry, element))
                    .collect(),
            ),
            (ExprKind::Pairs(entries), Type::Dict { key, value: held })
                if entries.iter().any(|(key, _)| key.is_connection()) =>
            {
                ExprKind::Pairs(
                    entries
                        .iter()
                        .map(|(name, entry)| (parts.part(name, key), parts.part(entry, held)))
                        .collect(),
                )
            }
            _ => return None,
        };
        let body = Expr {
            kind,
            ty: value.ty.clone(),
            at: value.at,
            category: ValueCategory::Value,
            widened: false,
        };
        let template = FunctionType {
            value: true,
            parameters: parts
                .locals
                .iter()
                .map(|local| FunctionParameter::Fixed {
                    name: Some(local.name.clone()),
                    ty: local.ty.clone(),
                })
                .collect(),
            named_pack: None,
            result: Some(value.ty.clone()),
            result_admits_none: false,
            reference: false,
        };
        let function = AnonymousFunction {
            at: value.at,
            template,
            body: Body {
                locals: parts.locals,
                statements: vec![Stmt::Return {
                    value: Some(body),
                    at: value.at,
                }],
            },
            captures: Vec::new(),
            pack_captures: Vec::new(),
            specialization: AnonymousSpecialization::default(),
            given: false,
        };
        let call = Expr {
            kind: ExprKind::Call {
                callee: Callee::Anonymous(Box::new(function)),
                arguments: parts.arguments,
                form: Form::Named,
                text: None,
                braced: Vec::new(),
                lifted: true,
            },
            ty: value.ty.clone(),
            at: value.at,
            category: value.category,
            widened: false,
        };
        Some(self.lift_parts(&call, &parts.given))
    }
}
