//! The `each` predicates that a declaration's `requires` states of the entries
//! of a type pack (GEN-10), and the keys that name those entries (GEN-17a),
//! for the reading of its body (GEN-7b). Part of the
//! `requires` checks ([`super`]).

use super::{conjoined_terms, pack_view};
use crate::body::terms::CollectionMode;
use crate::program::Binding;
use crate::types::{Argument, Constant, ConstantValue, GenericParameter, Type};
use crate::values::operands::SourceOperands;
use crate::values::pack_lengths::pack_member_at;
use crate::values::{SourceUse, Typer};
use hgl_diagnostics::Location;

/// GEN-17a: an ordinal in a tuple can denote an entry whose key is a name.
pub(super) struct MemberKey {
    pub(super) pack: Location,
    pub(super) key: Constant,
    pub(super) by_position: bool,
}

/// GEN-10: the body and binding of an each over pack types or keys.
pub(super) struct PackPredicate {
    pub(super) name: String,
    pub(super) pack: Location,
    pub(super) bound: Location,
    pub(super) of_types: bool,
    pub(super) body: SourceUse,
}

impl PackPredicate {
    pub(super) fn argument(&self, ty: &Type, key: &Constant) -> Argument {
        if self.of_types {
            Argument::Type(ty.clone())
        } else {
            Argument::Constant(key.clone())
        }
    }
}

impl Typer<'_> {
    /// GEN-10: only conjoined universal predicates constrain an arbitrary entry.
    pub(super) fn pack_predicates(&self, condition: &SourceUse) -> Vec<PackPredicate> {
        let mut quantifiers = Vec::new();
        conjoined_terms(
            condition,
            &|node| node.quantifier() == Some(CollectionMode::All),
            &mut quantifiers,
        );
        quantifiers
            .iter()
            .filter_map(|each| self.pack_predicate(each))
            .collect()
    }

    /// The generic pack `name` that a built-in `view` ranges over (GEN-10).
    pub(super) fn viewed_pack(
        &self,
        view: &SourceUse,
        name: &SourceUse,
    ) -> Option<&GenericParameter> {
        if self.binding(view).is_some() {
            return None;
        }
        let Binding::Local { at, .. } = self.binding(name)? else {
            return None;
        };
        let generics = &self.env.signature.generics;
        generics.iter().find(|generic| generic.at == *at)
    }

    pub(super) fn pack_predicate(&self, each: &SourceUse) -> Option<PackPredicate> {
        let (view, name) = pack_view(each.iteration_domain()?)?;
        let pack = self.viewed_pack(&view, &name)?;
        let bound = each.quantifier_name()?;
        Some(PackPredicate {
            pack: pack.at,
            bound: Location::new(self.env.file, bound.span),
            name: bound.text.to_string(),
            of_types: view.bare_name() == Some("types"),
            body: each.iteration_body()?,
        })
    }
}

/// GEN-10, GEN-17: the type that a quantifier speaks of in its body, `named`
/// being the name it binds and where: the name itself over types, and over the
/// keys of the pack `keys_of` the member there, `Ps[k]`.
pub(super) fn quantified_type(
    (name, at): (&str, Location),
    keys_of: Option<(Location, &str)>,
) -> Type {
    let name = name.to_owned();
    match keys_of {
        None => Type::Parameter { name, at },
        Some(pack) => {
            let text = name.clone();
            pack_member_at(pack, &text, ConstantValue::Parameter { name, at })
        }
    }
}
