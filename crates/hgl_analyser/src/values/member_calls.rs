//! Recognise a written member or index call before reading its
//! operands (GEN-19b, GEN-19d).
//! [`super::attribute_reads`] reads the member; [`super::children`] asks
//! here whether a value in a hook is only the base of such a read. Part of
//! the typing pass ([`super`]).

use super::{Typer, Written};
use crate::body::terms::{CoreName, Role};
use crate::program::DeclarationKind;
use crate::types::{ConstantValue, Detail, NamedKind, Scalar, Signature, Type};
use crate::values::operands::SourceOperands;
use crate::values::written::OperandUses;

/// The member a constant name reads (GEN-19b).
pub(super) enum MemberName {
    /// The member's name.
    Field(String),
    /// GEN-8c, CTRL-15: a generic value parameter or field pass gives it.
    Instance(ConstantValue),
}

impl<'a> Typer<'a> {
    /// GEN-19b: the value and the name of a call that is written as a
    /// member read: of core's `getattr_`, its name a constant. Reads
    /// nothing, so a value can be told to be the base of the read before
    /// it is read itself.
    pub(super) fn member_call(&self, call: Written<'_>) -> Option<(Written<'a>, MemberName)> {
        let (value, name) = self.projection_call(call, CoreName::GetAttr)?;
        let read = self.member_name(name).or_else(|| {
            let (_, selector) = self.loop_field_selector(name)?;
            Some(MemberName::Instance(selector))
        })?;
        Some((value, read))
    }

    /// CTRL-15, GEN-19b: keep the name binder as the deferred selector.
    /// A two-name loop binds the field type at a different location.
    pub(super) fn loop_field_selector(
        &self,
        name: Written<'_>,
    ) -> Option<(&super::read_flow::FieldBinding, ConstantValue)> {
        let local = self.local_use(name.ungrouped())?;
        let field = self
            .flow
            .fields()
            .iter()
            .find(|field| field.name == local)?;
        let binder = &self.flow.locals()[local];
        let selector = ConstantValue::Parameter {
            name: binder.name.clone(),
            at: binder.at,
        };
        Some((field, selector))
    }

    /// GEN-19d: the base and key of a written core index, in slot order.
    pub(super) fn index_call(&self, call: Written<'_>) -> Option<(Written<'a>, Written<'a>)> {
        self.projection_call(call, CoreName::GetItem)
    }

    fn projection_call(
        &self,
        call: Written<'_>,
        identity: CoreName,
    ) -> Option<(Written<'a>, Written<'a>)> {
        let call = call.retain();
        let (callee, list) = match call.callee() {
            Some(callee) if !callee.is_name() => return None,
            Some(callee) => (callee, call),
            // GEN-8: a call that writes its generic arguments.
            None => (call.clone(), call.construction()),
        };
        let public = self.projection_operator(identity, self.named_declarations(&callee)?)?;
        let list = self.env.program.operand_use(list.owner, list.used);
        self.projection_inputs(list, public)
    }

    /// Core's operator `identity`, `getattr_` or `getitem_`, among what a
    /// callee names, by its signature.
    pub(super) fn projection_operator(
        &self,
        identity: CoreName,
        (module, declarations): (usize, &[usize]),
    ) -> Option<&'a Signature> {
        let program = self.env.program;
        if Some(module) != program.core() {
            return None;
        }
        let declaration = declarations.iter().copied().find(|&declaration| {
            let declared = &program.modules[module].declarations[declaration];
            declared.kind == DeclarationKind::Operator && declared.name == identity.identity()
        })?;
        match program.modules[module].details.get(declaration) {
            Some(Detail::Callable(public)) => Some(public),
            _ => None,
        }
    }

    /// GEN-19b: the member a `str` constant names. `None` for a name that
    /// is no constant.
    pub(super) fn member_name(&self, name: Written<'_>) -> Option<MemberName> {
        match self.read_value(name, Some(&Type::Scalar(Scalar::Str))) {
            Ok(ConstantValue::Str(field)) => Some(MemberName::Field(field)),
            Ok(value) if value.names_one_of(&self.env.generic_locations()) => {
                Some(MemberName::Instance(value))
            }
            _ => None,
        }
    }

    /// The value and the name or the key that a call of core's `identity`
    /// gives. `None` for a call of anything else, and for any other shape,
    /// which the operator's own reading reports.
    pub(super) fn projection_operands<'b>(
        &self,
        call: Written<'b>,
        identity: CoreName,
        found: (usize, &[usize]),
    ) -> Option<(&'a Signature, Written<'b>, Written<'b>)> {
        let public = self.projection_operator(identity, found)?;
        let (base, key) = self.projection_inputs(call, public)?;
        Some((public, base, key))
    }

    /// The value and the name or the key a call of `public` gives, by
    /// position or by the operator's parameter names (EXPR-2).
    pub(super) fn projection_inputs<'b>(
        &self,
        call: Written<'b>,
        public: &Signature,
    ) -> Option<(Written<'b>, Written<'b>)> {
        if call
            .inputs()
            .iter()
            .any(|input| matches!(input.role, Role::Spread | Role::Configuration(_)))
        {
            return None;
        }
        let [Some(value), Some(name)] = self.ordinary_slots(call, public)? else {
            return None;
        };
        Some((value, name))
    }

    /// What `call` gives each of the first N ordinary parameters of `public`,
    /// by position or by name (EXPR-2). `None` where it gives one twice, or
    /// one that is not among them, or one by position after a named one:
    /// "positional arguments come first".
    pub(super) fn ordinary_slots<'b, const N: usize>(
        &self,
        call: Written<'b>,
        public: &Signature,
    ) -> Option<[Option<Written<'b>>; N]> {
        let mut slots = [None; N];
        let mut named = false;
        for (position, (label, value)) in self.supplied(call).enumerate() {
            let slot = match label {
                None if named => return None,
                None => position,
                Some(label) => {
                    named = true;
                    (public.parameters.iter())
                        .filter(|parameter| !parameter.configuration)
                        .position(|parameter| parameter.name == label.text.as_ref())?
                }
            };
            if slots.get_mut(slot)?.replace(value).is_some() {
                return None;
            }
        }
        Some(slots)
    }

    /// True when `ty` is a struct with the member `name`, or one whose
    /// member only an instance names.
    pub(super) fn struct_member(&self, ty: &Type, name: &MemberName) -> bool {
        let Type::Named {
            module,
            declaration,
            kind: NamedKind::Struct,
            ..
        } = ty
        else {
            return false;
        };
        let Some(Detail::Struct(read)) =
            self.env.program.modules[*module].details.get(*declaration)
        else {
            return false;
        };
        match name {
            MemberName::Field(name) => read.members.iter().any(|member| member.name == *name),
            MemberName::Instance(_) => true,
        }
    }
}
