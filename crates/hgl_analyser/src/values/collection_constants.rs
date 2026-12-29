//! EXPR-9 and EXPR-22 reject a repeated constant dictionary key or set member
//! at its second occurrence. Runtime expressions continue to use collection equality.

use std::collections::HashMap;
use std::collections::hash_map::Entry;

use super::Written;
use hgl_diagnostics::{Category, Location};

use super::Typer;
use crate::types::{ConstantValue, Scalar, Type};
use crate::{codes, error};

impl Typer<'_> {
    pub(super) fn check_collection_constants<'a>(
        &mut self,
        nodes: impl Iterator<Item = Written<'a>>,
        collection: &Type,
    ) {
        let (ty, set) = match collection {
            Type::Dict { key, .. } => (key.as_ref(), false),
            Type::Set(element) => (element.as_ref(), true),
            _ => return,
        };
        let mut known = HashMap::new();
        let mut symbolic: Vec<(Option<String>, ConstantValue, Location)> = Vec::new();
        for node in nodes {
            // TYPE-8: fit erases the source type. Keep it alongside
            // the key so that, for example, i64? and str? nulls differ.
            let expected = super::fit::whole(ty).then_some(ty);
            let Ok(read) = self.typed_value(node, expected) else {
                continue;
            };
            let contained = if *ty == Type::Scalar(Scalar::Any) {
                read.contained_type()
            } else {
                None
            };
            let Ok(value) = crate::constant::fit(read, expected, self.env.program) else {
                continue;
            };
            // EXPR-9, GEN-7l: a key or a member that a generic argument
            // decides may repeat another in the instance.
            self.defer_value_check(&value, node);
            let at = node.at();
            let first = if let Some(key) = value.key() {
                match known.entry((contained, key)) {
                    Entry::Occupied(entry) => Some(*entry.get()),
                    Entry::Vacant(entry) => {
                        entry.insert(at);
                        None
                    }
                }
            } else if let Some((_, _, first)) = symbolic
                .iter()
                .find(|(ty, old, _)| *ty == contained && old.same(&value) == Some(true))
            {
                Some(*first)
            } else {
                if value.same(&value) == Some(true) {
                    symbolic.push((contained, value, at));
                }
                None
            };
            if let Some(first) = first {
                let report = if set {
                    crate::constant::duplicate_set_member(first, at)
                } else {
                    error(
                        Category::Type,
                        codes::DICT_DUPLICATE_KEY,
                        at,
                        "this dictionary key is the same constant as an earlier key".to_string(),
                        "EXPR-9",
                    )
                    .with_related(first, "first written here")
                };
                // ERR-9: a required constant may already have reported
                // this pair of occurrences before the expression read.
                if !self.results.diagnostics.as_slice().contains(&report) {
                    self.results.diagnostics.emit(report);
                }
            }
        }
    }
}
