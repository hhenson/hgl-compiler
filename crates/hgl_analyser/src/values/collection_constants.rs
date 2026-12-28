//! EXPR-9 and EXPR-22 reject a repeated constant dictionary key or set member
//! at its second occurrence. Runtime expressions continue to use collection equality.

use std::collections::HashMap;
use std::collections::hash_map::Entry;

use super::Written;
use hgl_diagnostics::{Category, Location};

use super::Typer;
use crate::types::{ConstantValue, Detail, Type};
use crate::values::operands::SourceOperands;
use crate::{codes, error};

impl Typer<'_> {
    /// EXPR-9, EXPR-22, TYPE-25: for a literal constructor whose fields
    /// are all constants, compare just the declared parts. In particular
    /// a runtime argument outside the projection still makes the entry
    /// nonconstant. Leave defaults and unresolved paths to evaluation.
    fn constant_key(&self, node: Written<'_>, ty: &Type) -> Option<ConstantValue> {
        let Type::Keyed(_, paths) = ty else {
            return self.read_value(node, Some(ty)).ok();
        };
        let call = node.ungrouped().retain();
        let (module, &[declaration]) = self.named_declarations(&call.callee()?)? else {
            return None;
        };
        let Detail::Struct(read) = self.env.program.modules[module].details.get(declaration)?
        else {
            return None;
        };
        let mut fields = HashMap::new();
        for (label, value) in super::operands::arguments_of(&call) {
            let name = label?.text;
            let field = read
                .members
                .iter()
                .find(|field| field.name == name.as_ref())?;
            let constant = self.read_value(value.view(), Some(&field.ty)).ok()?;
            if !crate::constant::worked_out(&constant) {
                return None;
            }
            fields.insert(name, constant);
        }
        if fields.len() != read.members.len() {
            return None;
        }
        let mut parts = Vec::new();
        for path in paths {
            parts.push(if path == "type" {
                ConstantValue::Str(format!("{module}.{declaration}"))
            } else {
                fields.get(path.strip_prefix('.')?)?.clone()
            });
        }
        Some(ConstantValue::Tuple(parts))
    }

    pub(super) fn check_collection_constants<'a>(
        &mut self,
        nodes: impl Iterator<Item = Written<'a>>,
        collection: &Type,
    ) {
        let (ty, code, message) = match collection {
            Type::Dict { key, .. } => (
                key.as_ref(),
                codes::DICT_DUPLICATE_KEY,
                "this dictionary key is the same constant as an earlier key",
            ),
            Type::Set(element) => (
                element.as_ref(),
                codes::SET_DUPLICATE_MEMBER,
                "this member of the set is the same constant as an earlier member",
            ),
            _ => return,
        };
        let mut known = HashMap::new();
        let mut symbolic: Vec<(ConstantValue, Location)> = Vec::new();
        for node in nodes {
            let Some(value) = self.constant_key(node, ty) else {
                continue;
            };
            // EXPR-9, GEN-7l: a key or a member that a generic argument
            // decides may repeat another in the instance.
            self.defer_value_check(&value, node);
            let at = node.at();
            let first = if let Some(key) = value.key() {
                match known.entry(key) {
                    Entry::Occupied(entry) => Some(*entry.get()),
                    Entry::Vacant(entry) => {
                        entry.insert(at);
                        None
                    }
                }
            } else if let Some((_, first)) = symbolic
                .iter()
                .find(|(old, _)| old.same(&value) == Some(true))
            {
                Some(*first)
            } else {
                if value.same(&value) == Some(true) {
                    symbolic.push((value, at));
                }
                None
            };
            if let Some(first) = first {
                self.results.diagnostics.emit(
                    error(Category::Type, code, at, message.to_string(), "EXPR-9")
                        .with_related(first, "first written here"),
                );
            }
        }
    }
}
