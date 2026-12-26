//! FN-16, TIME-10: lower the endpoints a node's reference result can
//! designate. Wiring needs one candidate per path. A write also needs
//! the particular index or key to evaluate when that write executes.

use hgl_analyser::hir::{Body, Expr, ExprKind};
use hgl_analyser::{ConstantValue, Program, Signature, Type};
use hgl_diagnostics::Location;

use crate::nodes::{Designated, designated, designations, is_reference};
use crate::types::fields_of;

/// A logical designation (FN-16). The selector is `()` for a candidate
/// shared by all writes and `&Expr` for one particular write.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Designation<S = ()> {
    /// The temporal input's local.
    pub local: usize,
    /// How the result takes its designation.
    pub path: Path<S>,
    /// The expression at this write, or the first use of this candidate.
    pub at: Location,
}

/// FN-16: only a whole reference parameter is sampled. Every other
/// path follows rebinding, even a child of a reference parameter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Path<S = ()> {
    /// Sample the current designation of a reference parameter.
    Sample,
    /// Follow an ordinary input whole.
    Whole,
    /// A fixed list has one path, whatever index a write supplies.
    Position {
        /// Positive size, if resolved.
        extent: Option<i64>,
        /// The index supplied at this write.
        index: S,
    },
    /// Follow a growing list at the index given by the write.
    Element(S),
    /// Follow the dictionary entry at the key given by the write.
    Key(S),
    /// Follow a sequence of struct fields and tuple positions.
    Field {
        /// Member indices, outermost first.
        members: Vec<usize>,
        /// The declared type after substituting generic arguments, if known.
        // Box keeps this variant small for the much more common scalar paths.
        ty: Option<Box<Type>>,
    },
}

/// FN-16: distinct paths in first-use order across both `out =` and
/// `return`. Reusing a path never moves it or fixes its selector.
pub fn candidates(program: &Program, signature: &Signature, body: &Body) -> Vec<Designation> {
    if !signature.reference {
        return Vec::new();
    }
    // Compare only the input and member path. Resolve a field type once
    // for each distinct path, even when several handlers write it.
    let mut unique = Vec::new();
    for (local, how, at) in designations(&body.locals, Some(signature), &body.statements) {
        if !unique
            .iter()
            .any(|(input, path, _)| *input == local && *path == how)
        {
            unique.push((local, how, at));
        }
    }
    unique
        .into_iter()
        .map(|(local, how, at)| Designation {
            local,
            path: path(program, signature, body, local, how, || ()),
            at,
        })
        .collect()
}

/// FN-16: the path and selector of this particular write. A child
/// outside the forms recognised by [`designated`] has no path here.
pub fn write<'a>(
    program: &Program,
    signature: &Signature,
    body: &Body,
    value: &'a Expr,
) -> Option<Designation<&'a Expr>> {
    if !signature.reference {
        return None;
    }
    let (local, how) = designated(&body.locals, Some(signature), value)?;
    // Only the three indexed forms of `designated` ask for a selector.
    let path = path(program, signature, body, local, how, || {
        let ExprKind::ChildEndpointOf(child) = &value.kind else {
            unreachable!("an indexed designation names a child");
        };
        let ExprKind::Index { index, .. } = &child.kind else {
            unreachable!("an indexed designation has a selector");
        };
        index.as_ref()
    });
    Some(Designation {
        local,
        path,
        at: value.at,
    })
}

fn path<S>(
    program: &Program,
    signature: &Signature,
    body: &Body,
    local: usize,
    how: Designated,
    selector: impl FnOnce() -> S,
) -> Path<S> {
    let ty = &body.locals[local].ty;
    match how {
        Designated::Whole if is_reference(&body.locals, Some(signature), local) => Path::Sample,
        Designated::Whole => Path::Whole,
        Designated::Position => Path::Position {
            extent: fixed_size(ty),
            index: selector(),
        },
        Designated::Element => Path::Element(selector()),
        Designated::Key => Path::Key(selector()),
        Designated::Field(members) => Path::Field {
            ty: field_path_type(program, ty, &members).map(Box::new),
            members,
        },
    }
}

/// The field's HGL type along a struct field path `path` starting from `root`.
fn field_path_type(program: &Program, root: &Type, path: &[usize]) -> Option<Type> {
    let mut ty = root.clone();
    for &member in path {
        ty = match &ty {
            Type::Tuple(positions) => positions.get(member)?.clone(),
            _ => fields_of(program, &ty)?.get(member)?.1.clone(),
        };
    }
    Some(ty)
}

/// The size of `ty`, where it is a fixed list of a positive size.
fn fixed_size(ty: &Type) -> Option<i64> {
    match ty {
        Type::List {
            size: Some(size), ..
        } => match size.value {
            ConstantValue::Int(count) if count > 0 => Some(count),
            _ => None,
        },
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use hgl_analyser::hir::{Node, walk_statement_nodes};
    use hgl_analyser::{Detail, Scalar};

    use super::*;
    use crate::tests::program;

    fn node<'a>(program: &'a Program, name: &str) -> (&'a Signature, &'a Body) {
        let module = program.module("m").unwrap();
        let index = module
            .declarations
            .iter()
            .position(|decl| decl.name == name)
            .unwrap();
        let Detail::Callable(signature) = &module.details[index] else {
            panic!("expected a node");
        };
        (signature, module.bodies[index].as_ref().unwrap())
    }

    /// FN-16, TIME-10: sampling an input whole does not suppress following
    /// its children. Resolve a generic field through a tuple position.
    #[test]
    fn a_reference_is_sampled_whole_and_followed_by_path() {
        let program = program(&[(
            "m.hgl",
            r#"module m
struct Box<T> { item: T }
fn whole(ref data: tuple<bool, Box<i64>>) -> ref tuple<bool, Box<i64>> {
    when { return data }
}
fn child(ref data: tuple<bool, Box<i64>>) -> ref i64 {
    when { return data[1].item }
}
fn plain(data: i64) -> i64 {
    when { return data }
}
"#,
        )]);
        // The two returns have different types. Combine the analysed hooks
        // over the same input to exercise both paths in one candidate list.
        let (signature, whole) = node(&program, "whole");
        let (_, child) = node(&program, "child");
        let mut both = whole.clone();
        both.statements.extend_from_slice(&child.statements);
        let found = candidates(&program, signature, &both);
        assert_eq!(found.len(), 2);
        assert_eq!((found[0].local, &found[0].path), (0, &Path::Sample));
        assert_eq!(found[1].local, 0);
        assert_eq!(
            found[1].path,
            Path::Field {
                members: vec![1, 0],
                ty: Some(Box::new(Type::Scalar(Scalar::I64))),
            }
        );

        let (ordinary, plain) = node(&program, "plain");
        assert!(candidates(&program, ordinary, plain).is_empty());
        assert!(candidates(&program, ordinary, &both).is_empty());
    }

    /// FN-16, TYPE-10: repeated writes keep their own selector expressions
    /// and source locations, but share one path in first-use order.
    #[test]
    fn indexed_writes_share_candidates_but_keep_their_selectors() {
        let source = r#"module m
fn pick(first: i64, second: i64, key: str, plain: i64, live: list<i64>,
        book: dict<str, i64>, ref fixed: list<i64, 3>) -> ref i64 {
    inject out
    when {
        out = fixed[second]
        out = book[key]
        out = plain
        out = live[first]
        return fixed[first]
    }
}
"#;
        let program = program(&[("m.hgl", source)]);
        let (signature, body) = node(&program, "pick");
        let found = candidates(&program, signature, body);
        assert_eq!(
            found
                .iter()
                .map(|item| (item.local, &item.path))
                .collect::<Vec<_>>(),
            [
                (
                    6,
                    &Path::Position {
                        extent: Some(3),
                        index: ()
                    }
                ),
                (5, &Path::Key(())),
                (3, &Path::Whole),
                (4, &Path::Element(())),
            ]
        );

        let mut writes = Vec::new();
        walk_statement_nodes(&body.statements, &mut |node| {
            if let Node::Expression(value) = node
                && let Some(item) = write(&program, signature, body, value)
            {
                writes.push(item);
            }
        });
        assert_eq!(writes.len(), 5);
        for (item, written) in found.iter().zip(&writes) {
            assert_eq!(item.at, written.at);
        }
        assert_ne!(writes[0].at, writes[4].at);
        let spelling = |expr: &Expr| {
            let span = expr.at.span;
            &source[span.start as usize..span.end as usize]
        };
        let [
            Path::Position {
                extent: Some(3),
                index: left,
            },
            Path::Key(key),
            Path::Whole,
            Path::Element(live),
            Path::Position {
                extent: Some(3),
                index: right,
            },
        ] = writes.iter().map(|item| &item.path).collect::<Vec<_>>()[..]
        else {
            panic!("unexpected writes: {writes:?}");
        };
        assert_eq!(
            [
                spelling(left),
                spelling(key),
                spelling(live),
                spelling(right)
            ],
            ["second", "key", "first", "first"]
        );
        assert_ne!(live.at, right.at);
    }
}
