//! Reads type expansions and dependent call packs in the analyser (GEN-10, FN-8, GEN-17).

use hgl_diagnostics::{Category, Location};

use super::declarations::cardinality;
use super::{Holds, Reader, type_input};
use crate::body::terms::{CoreName, Head, Input, NameKey, Operand, Role, Term, TypeConstructor};
use crate::body::walk;
use crate::body::{TokenSite, Use, WrittenForm};
use crate::constant::{self, Fault};
use crate::program::{Binding, DependentPack, LocalKind};
use crate::types::{Constant, GenericKind, Parameter, ReflectedPack, Scalar, Type};
use crate::{codes, error};

impl<'a> Reader<'a> {
    /// GEN-10: only `...Ts` naming a type pack of this declaration can
    /// use the existing bare-pack reading. Decline other patterns until
    /// #1349, even when the operand alone would be a valid argument.
    pub(super) fn check_expansions(&mut self, holder: Use) -> bool {
        let body = self.body();
        let Term::Apply { inputs, .. } = body.term(holder.term) else {
            return true;
        };
        let mut accepted = true;
        for input in inputs.iter().filter(|input| input.role == Role::Generic) {
            // GEN-10: only an expansion has a generic input site
            // distinct from the type it wraps.
            if input.at == input.value.at {
                continue;
            }
            let origin = body.origin(input.at);
            let ty = input.value;
            if self.named_type(ty) && self.bare_named_type(ty) && self.pack_binding(ty).is_some() {
                continue;
            }
            accepted = false;
            // ERR-9: a missing operand or a name the resolver already
            // rejected has no pattern to diagnose.
            if !body.origin(ty.at).is_written()
                || self.diagnostics.as_slice().iter().any(|report| {
                    report.severity == hgl_diagnostics::Severity::Error
                        && report.primary.file == self.file
                        && (origin.span.start..origin.span.end).contains(&report.primary.span.start)
                })
            {
                continue;
            }
            self.diagnostics.emit(crate::local_error(
                Category::Type,
                codes::local::PACK_PATTERN,
                self.at(origin.span),
                "this compiler can expand only the name of a declared type pack".to_string(),
                "GEN-10",
            ));
        }
        if !accepted && self.in_signature {
            // GEN-13: an unread argument cannot settle a parameter's kind.
            let names: Vec<_> = self.named_generics(holder).collect();
            for at in names {
                self.note_open(at);
            }
        }
        accepted
    }

    /// GEN-17: the named pack in a function type names a generic type
    /// pack. `input` is the function type's input that writes it, and
    /// `pack` its pack type.
    pub(super) fn reflected_pack(&mut self, input: &Input, pack: Use) -> Option<ReflectedPack> {
        let body = self.body();
        let written = type_input(body, pack)?;
        if self.bare_named_type(written)
            && let Some(name) = self.name_of(written)
            && let Some(at) = self.pack_binding(written)
        {
            return Some(ReflectedPack {
                at,
                name: name.text.to_string(),
                bounds: cardinality(body, self.input_cardinality(input)),
            });
        }
        self.diagnostics.emit(error(
            Category::Type,
            codes::PACK_UNDECLARED,
            self.location(written),
            "the function type's named pack must name a generic type pack".to_string(),
            "GEN-17",
        ));
        None
    }

    /// GEN-10: the cardinality written after a function type's pack input,
    /// `...{Fields}{1:*}`: a child its input's grammar keeps after the
    /// pack, which the builder holds under the input's recovered gap.
    fn input_cardinality(&self, input: &Input) -> Option<crate::body::OriginId> {
        let body = self.body();
        let Term::Gap { surviving } = body.term(input.value.term) else {
            return None;
        };
        // GEN-10: select the written bounds after the pack.
        surviving
            .iter()
            .skip(1)
            .map(|child| walk::own(body, *child).at)
            .find(|at| body.origin(*at).form == WrittenForm::Cardinality)
    }

    /// FN-8: `for` names a function parameter and `without` names one or
    /// more generic value parameters supplying a name or set of names.
    /// `pack` is the pack type whose clause it is.
    pub(super) fn dependent_pack(
        &mut self,
        pack: Use,
        parameters: &[Parameter],
    ) -> Option<DependentPack> {
        let body = self.body();
        let Term::Apply { inputs, .. } = body.term(walk::own(body, pack).term) else {
            return None;
        };
        // The clause's names: the callable after `for`, and each key
        // after `without`.
        let name_of = |input: &Input| match body.term(input.value.term) {
            Term::Ref(NameKey::Lexical(path)) => Some((input.value, walk::path_name(path)?)),
            _ => None,
        };
        let (callee, function) = inputs
            .iter()
            .find(|input| input.role == Role::Operand(Operand::For))
            .and_then(name_of)?;
        let exclusions: Vec<_> = inputs
            .iter()
            .filter(|input| input.role == Role::Operand(Operand::Excluded))
            .filter_map(name_of)
            .collect();
        let binding = self.binding(callee)?;
        let function_at = match binding {
            Binding::Local {
                at,
                kind: LocalKind::Parameter,
            } if parameters.iter().any(|parameter| {
                parameter.at == *at && matches!(parameter.ty, Type::Function(_))
            }) =>
            {
                *at
            }
            _ => {
                self.pack_type_error(
                    function,
                    "must name a parameter that takes a function",
                    "FN-8",
                );
                return None;
            }
        };
        let mut without = Vec::new();
        for (reference, name) in exclusions {
            let binding = self.binding(reference)?;
            if let Binding::Local {
                at,
                kind: LocalKind::GenericParameter,
            } = binding && self.value_type(*at).is_some_and(|ty| {
                *ty == Type::Scalar(Scalar::Str)
                    || matches!(ty, Type::Set(element) if **element == Type::Scalar(Scalar::Str))
            }) {
                without.push(*at);
            } else {
                self.pack_type_error(
                    name,
                    "must name a generic value parameter of type `str` or `set<str>`",
                    "FN-8",
                );
                return None;
            }
        }
        Some(DependentPack {
            function: function_at,
            without,
        })
    }

    /// The two bare names of a pack member in either written form
    /// (GEN-17): `Ps[arg]` read as a type, or as an index whose base and
    /// key are lone names.
    fn pack_member_names(&self, used: Use) -> Option<(Use, Use)> {
        let body = self.body();
        let used = walk::own(body, used);
        let Term::Apply { inputs, .. } = body.term(used.term) else {
            return None;
        };
        let operand = |slot: Operand| {
            inputs
                .iter()
                .find(|input| input.role == Role::Operand(slot))
                .map(|input| input.value)
        };
        let (base, key) = (operand(Operand::Base)?, operand(Operand::Key)?);
        if super::constructor_of(body, used) == Some(TypeConstructor::PackMember) {
            let name = |part: Use| match body.term(part.term) {
                Term::Ref(NameKey::Lexical(path)) => path.first().map(|_| part),
                _ => None,
            };
            return Some((name(base)?, name(key)?));
        }
        // GEN-17: a lone name has no child of its own, a qualified name included.
        let bare_name = |operand: Use| {
            let bare = body.origin(operand.at).form == WrittenForm::Name
                && match body.term(operand.term) {
                    Term::Ref(NameKey::Lexical(path)) => !path.iter().any(TokenSite::is_qualifier),
                    _ => false,
                };
            if bare { Some(operand) } else { None }
        };
        Some((bare_name(base)?, bare_name(key)?))
    }

    /// The parser keeps the ordinary index tree for an ambiguous
    /// operand. It denotes a type here when its base names a type pack.
    pub(super) fn indexed_pack(&self, used: Use) -> bool {
        let body = self.body();
        let direct = walk::own(body, used);
        body.term_site(direct.term) == direct.at
            && matches!(
                body.term(direct.term),
                Term::Apply {
                    head: Head::Identity(CoreName::GetItem),
                    ..
                }
            )
            && self
                .pack_member_names(used)
                .is_some_and(|(pack, _)| self.pack_binding(pack).is_some())
    }

    /// GEN-17: a key by itself in a constraint is a value, as in
    /// `key in arg_keys(As)`. The parser reads such a bare name as a type.
    pub(super) fn constraint_pack_key(&self, used: Use) -> bool {
        self.named_type(used)
            && self.bare_named_type(used)
            && matches!(self.holds(used), Holds::Relation | Holds::Set)
            && matches!(
                self.binding(used),
                Some(Binding::Local {
                    kind: LocalKind::PackKey,
                    ..
                })
            )
    }

    /// GEN-17: before specialization a member type carries its pack
    /// binding and key. The key's value can be a name or a position.
    pub(super) fn pack_member(&mut self, used: Use) -> Type {
        let Some((base, index)) = self.pack_member_names(used) else {
            return Type::Unknown;
        };
        let (Some(name), Some(key)) = (self.name_of(base), self.name_of(index)) else {
            return Type::Unknown;
        };
        let Some(pack) = self.pack_binding(base) else {
            if self.binding(base).is_some() {
                self.diagnostics.emit(error(
                    Category::Type,
                    codes::TYPE_NOT_A_TYPE,
                    self.at(name.span),
                    format!("`{}` does not name a type pack", name.text),
                    "GEN-17",
                ));
            }
            return Type::Unknown;
        };
        let read = self.constant_scope(|scope| constant::named((self.owner, index), scope));
        let value = read.and_then(|read| {
            let wrong_type = read.ty().is_some_and(|ty| {
                !matches!(
                    ty,
                    Type::Scalar(Scalar::Str | Scalar::I64)
                        | Type::Parameter { .. }
                        | Type::PackMember { .. }
                        | Type::Unknown
                )
            });
            let generic_type = matches!(
                self.binding(index),
                Some(Binding::Local { at, kind: LocalKind::GenericParameter })
                    if self.value_type(*at).is_none()
            );
            if wrong_type || generic_type {
                return Err(Fault::NotConstant);
            }
            constant::fit(read, None, self.program)
        });
        match value {
            Ok(value) => Type::PackMember {
                pack,
                name: name.text.to_string(),
                key: Constant {
                    text: key.text.to_string(),
                    value,
                },
            },
            Err(Fault::Reported) => Type::Unknown,
            Err(_) => {
                self.pack_type_error(
                    key,
                    "must name a compile-time `str` or `i64` pack key",
                    "GEN-17",
                );
                Type::Unknown
            }
        }
    }

    /// True when the named type `used` writes no child of its own: no
    /// qualification and no generic arguments.
    pub(super) fn bare_named_type(&self, used: Use) -> bool {
        let body = self.body();
        match body.term(walk::own(body, used).term) {
            Term::Ref(NameKey::Lexical(path)) => !path.iter().any(TokenSite::is_qualifier),
            _ => false,
        }
    }

    fn pack_binding(&self, used: Use) -> Option<Location> {
        let Binding::Local {
            at,
            kind: LocalKind::GenericParameter,
        } = self.binding(used)?
        else {
            return None;
        };
        self.generics
            .iter()
            .any(|generic| generic.at == *at && matches!(generic.kind, GenericKind::Pack { .. }))
            .then_some(*at)
    }

    fn pack_type_error(&mut self, name: &TokenSite, expects: &str, rule: &'static str) {
        self.diagnostics.emit(error(
            Category::Type,
            codes::TYPE_MISMATCH,
            self.at(name.span),
            format!("`{}` {expects}", name.text),
            rule,
        ));
    }
}
