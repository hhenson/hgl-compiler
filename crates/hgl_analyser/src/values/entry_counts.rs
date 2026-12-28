//! The sizes that written lists and list comprehensions give a sized
//! place: `[1, 2, 3]` read for a `list<T, N>` is a `list<i64, 3>`
//! (TYPE-10, EXPR-9, EXPR-17). Layer 8, below the inference and the
//! operator candidates that read them. Part of the typing pass ([`super`]).

use super::Written;
use super::fit::{entry_count, not_null};
use crate::body::terms::Aggregate;
use crate::hir::{self, Expr};
use crate::types::{ConstantValue, Type};

/// GEN-16h, TYPE-10: [`counted`] for a requirement option, whose
/// written entries are available from the source before HIR exists.
pub(super) fn counted_option(pattern: &Type, node: Written<'_>, actual: &mut Type) {
    let node = node.ungrouped();
    match (node.aggregate(), not_null(Some(pattern)), actual) {
        (
            Some(Aggregate::Sequence),
            Some(Type::List {
                element: item,
                size: wanted,
            }),
            Type::List { element, size },
        ) => {
            if wanted.is_some() && size.is_none() {
                *size = entry_count(node.entries().count());
            }
            if let Some(nested) = node
                .entries()
                .find(|entry| entry.ungrouped().aggregate().is_some())
            {
                counted_option(item, nested, element);
            }
        }
        (Some(Aggregate::Product), Some(Type::Tuple(patterns)), Type::Tuple(types)) => {
            for ((ty, pattern), entry) in types.iter_mut().zip(patterns).zip(node.entries()) {
                counted_option(pattern, entry, ty);
            }
        }
        _ => {}
    }
}

/// `actual`, the type `value` was read with where nothing was expected of
/// it, with each list written out that `pattern` gives a sized place given
/// the number of its entries for its size, at any depth of lists and tuples
/// written out: `[1, 2, 3]` for a `list<T, N>` is a `list<i64, 3>`. TYPE-10
/// and EXPR-9: "The annotation selects the collection type. So does the
/// type of a parameter or a field, whether or not its element types are
/// bound". A list that is not written there, a local's `list<i64>`, has no
/// count to give, and stays as it is. A comprehension can supply the
/// number of passes established when reading its iterable (EXPR-17).
pub(super) fn counted(pattern: &Type, value: &Expr, actual: Type) -> Type {
    match (pattern, &value.kind, actual) {
        (Type::Nullable(pattern), _, actual) => counted(pattern, value, actual),
        // EXPR-17: a fixed iterable can pass on a generic count. An
        // unknown count awaiting selection supplies no evidence. The
        // entry can give inner sizes even for an unsized outer place.
        (
            Type::List {
                element: pattern,
                size,
            },
            hir::ExprKind::ListComprehension {
                entry,
                collection_size,
                ..
            },
            Type::List { element, size: own },
        ) => {
            let extent = own.or_else(|| {
                size.as_ref()?;
                collection_size
                    .as_deref()
                    .filter(|count| {
                        crate::constant::worked_out(&count.value)
                            && !matches!(count.value, ConstantValue::Unknown)
                    })
                    .cloned()
            });
            Type::list(counted(pattern, entry, *element), extent)
        }
        (
            Type::List {
                element: pattern,
                size,
            },
            hir::ExprKind::Sequence(entries),
            Type::List { element, size: own },
        ) => {
            // The entries are of one type, which the first that is itself
            // written out gives its sizes. The others are held to it when
            // they are read again at the place's type.
            let element = match entries.iter().find(|entry| {
                matches!(
                    entry.kind,
                    hir::ExprKind::Sequence(_)
                        | hir::ExprKind::Tuple(_)
                        | hir::ExprKind::ListComprehension { .. }
                )
            }) {
                Some(entry) => counted(pattern, entry, *element),
                None => *element,
            };
            Type::list(
                element,
                own.or_else(|| size.as_ref().and_then(|_| entry_count(entries.len()))),
            )
        }
        // Entries that give no one type of their own, `[]` or two structs
        // of one abstract, are counted all the same.
        (Type::List { size: Some(_), .. }, hir::ExprKind::Sequence(entries), Type::Unknown) => {
            Type::list(Type::Unknown, entry_count(entries.len()))
        }
        // CTRL-10: a block is its value, and an `if` its branches, each
        // held to the place when it is read again.
        (
            _,
            hir::ExprKind::Block {
                value: Some(value), ..
            },
            actual,
        )
        | (_, hir::ExprKind::If { then: value, .. }, actual) => counted(pattern, value, actual),
        (Type::Tuple(patterns), hir::ExprKind::Tuple(entries), Type::Tuple(actuals))
            if patterns.len() == actuals.len() && entries.len() == actuals.len() =>
        {
            Type::Tuple(
                patterns
                    .iter()
                    .zip(entries)
                    .zip(actuals)
                    .map(|((pattern, entry), actual)| counted(pattern, entry, actual))
                    .collect(),
            )
        }
        (_, _, actual) => actual,
    }
}
