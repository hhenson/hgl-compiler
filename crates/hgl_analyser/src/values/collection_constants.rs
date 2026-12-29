//! EXPR-9 and EXPR-22 reject a repeated constant dictionary key or set member
//! at its second occurrence. Runtime expressions continue to use collection equality.

use super::{Typer, Written};
use crate::constant::Keyed;
use crate::types::Type;

impl Typer<'_> {
    pub(super) fn check_collection_constants<'a>(
        &mut self,
        nodes: impl Iterator<Item = Written<'a>>,
        collection: &Type,
    ) {
        let (ty, kind) = match collection {
            Type::Dict { key, .. } => (key.as_ref(), Keyed::Key),
            Type::Set(element) => (element.as_ref(), Keyed::Member),
            _ => return,
        };
        let mut written = crate::constant::Written::default();
        for node in nodes {
            // TYPE-8: fit erases the source type. Keep it alongside
            // the key so that, for example, i64? and str? nulls differ.
            let expected = super::fit::whole(ty).then_some(ty);
            let Ok(read) = self.typed_value(node, expected) else {
                continue;
            };
            let contained = read.contained_at(ty);
            let Ok(value) = crate::constant::fit(read, expected, self.env.program) else {
                continue;
            };
            // EXPR-9, GEN-7l: a key or a member that a generic argument
            // decides may repeat another in the instance.
            self.defer_value_check(&value, node);
            let at = node.at();
            if let Some(first) = written.repeats(contained, &value, at) {
                let report = kind.report(first, at);
                // ERR-9: a required constant may already have reported
                // this pair of occurrences before the expression read.
                if !self.results.diagnostics.as_slice().contains(&report) {
                    self.results.diagnostics.emit(report);
                }
            }
        }
    }
}
