//! `getattr_(x, name)` written with a constant name: the member read
//! `x.name` (GEN-19), the name of a field loop's pass among those
//! constants (CTRL-15). Part of the typing pass ([`super`]); the member
//! itself is read as [`super::members`] reads `x.name`.

use super::Written;
use crate::body::{
    TokenSite,
    terms::{CoreName, Role},
};

use super::Typer;
use super::fit::field_value_type;
use super::members::has_members;
use crate::declared::agree;
use crate::hir::{Expr, ExprKind, ValueCategory};
use crate::program::DeclarationKind;

use crate::types::{
    Argument, CallArguments, ConstantValue, Detail, NamedKind, Scalar, Signature, Type,
};

impl<'a> Typer<'a> {
    /// GEN-19: "`getattr_(x, name)` written with a name that is a
    /// constant (CTRL-15) is the read `x.name` and binds as that read
    /// does." The call names core's `getattr_` with its two arguments, and
    /// the name is a `str` constant: a literal, a constant, the name a
    /// field loop's pass binds, or a generic value parameter (GEN-8c),
    /// whose value each instance reads. `generics` is the generic
    /// arguments the call writes, when it writes them (GEN-8).
    ///
    /// `None` leaves the call to the operator's candidates (GEN-5): a name
    /// that is not a constant, and a value whose type has no member the
    /// language reads, which a program's own candidate can serve.
    pub(super) fn constant_member_read(
        &mut self,
        call: Written<'a>,
        callee: &TokenSite,
        found: (usize, &[usize]),
        generics: Option<&CallArguments>,
    ) -> Option<(ExprKind, Type)> {
        let public = self.member_operator(found)?;
        let (value, name) = self.member_read_operands(call, public)?;
        let at = name.at();
        if let Some(read) = self.member_name(name) {
            // The value is read once to learn its type. The read is
            // taken back when the language has no member of it to read.
            let mark = self.mark();
            let base = self.projection_base(value);
            let generic = self.generic_struct(&base.ty, &read);
            if !generic && !language_member(&base.ty) {
                self.take_back(mark, false);
                // GEN-7e: an instance selects as the use written with its
                // own types does, and there the type can be one the
                // language reads members of.
                if instance_type(&base.ty) {
                    self.results.defer_field_loop();
                }
                return None;
            }
            // GEN-7: each instance reads the body again, where the member
            // is the field of its own struct and the name is its value.
            if generic || matches!(read, MemberName::Instance) {
                self.results.defer_field_loop();
            }
            let written = match generics {
                Some(given) => {
                    let call = call.retain();
                    let given = self.explicit_generics(callee, public, &call, Some(given));
                    match given {
                        Some(given) if !given.faulty => given.fixed,
                        _ => return Some((ExprKind::Unread, Type::Unknown)),
                    }
                }
                None => Vec::new(),
            };
            let mut written = written.into_iter().map(|argument| match argument {
                Some(Argument::Type(ty)) => Some(ty),
                _ => None,
            });
            let base = self.fit_written(base, written.next().flatten(), member_owner);
            let MemberName::Field(field) = read else {
                return Some((ExprKind::Unread, Type::Unknown));
            };
            if matches!(base.kind, ExprKind::Unread) {
                return Some((ExprKind::Unread, Type::Unknown));
            }
            let (kind, ty) = self.member_of(base, &field, at);
            let result = Expr {
                kind,
                ty,
                at: call.at(),
                category: ValueCategory::Unsettled,
                widened: false,
            };
            let result = self.fit_written(result, written.next().flatten(), field_value_type);
            return Some((result.kind, result.ty));
        }
        // CTRL-15, GEN-7: in a generic body the loop's passes are composed
        // only in each instance, which reads the name as its constant. Here
        // the read of the value looped over is that pass's field value.
        let local = self.local_use(name.ungrouped())?;
        let (over, item) = self
            .flow
            .field_names()
            .iter()
            .find(|(bound, ..)| *bound == local)
            .map(|(_, over, item)| (over.clone(), item.clone()))?;
        let base = self.expression_use(value, None);
        let ty = match item {
            Some(item) if base.ty == over => item,
            _ => Type::Unknown,
        };
        Some((ExprKind::Unread, ty))
    }

    /// Core's `getattr_` among what a callee names, by its signature.
    fn member_operator(&self, (module, declarations): (usize, &[usize])) -> Option<&'a Signature> {
        let program = self.env.program;
        if Some(module) != program.core() {
            return None;
        }
        let declaration = declarations.iter().copied().find(|&declaration| {
            let declared = &program.modules[module].declarations[declaration];
            declared.kind == DeclarationKind::Operator
                && declared.name == CoreName::GetAttr.identity()
        })?;
        match program.modules[module].details.get(declaration) {
            Some(Detail::Callable(public)) => Some(public),
            _ => None,
        }
    }

    /// GEN-19b: the member a `str` constant names. `None` for a name that
    /// is no constant.
    fn member_name(&self, name: Written<'_>) -> Option<MemberName> {
        match self.read_value(name, Some(&Type::Scalar(Scalar::Str))) {
            Ok(ConstantValue::Str(field)) => Some(MemberName::Field(field)),
            Ok(value) if value.names_one_of(&self.env.generic_locations()) => {
                Some(MemberName::Instance)
            }
            _ => None,
        }
    }

    /// GEN-8, EXPR-5: `value` as the type a written generic argument says,
    /// fitted as an argument or a result of that type is. `read` is the
    /// type the member read itself takes or gives, which may be written too.
    fn fit_written(&mut self, value: Expr, held: Option<Type>, read: fn(&Type) -> Type) -> Expr {
        match held {
            Some(held) if !agree(&held, &value.ty) && !agree(&held, &read(&value.ty)) => {
                let reported = self.results.diagnostics.len();
                let value = self.fit(value, &held, "the generic argument written for it");
                if self.results.diagnostics.len() == reported {
                    return value;
                }
                // ERR-9: one report for one mismatch.
                Expr {
                    kind: ExprKind::Unread,
                    ty: Type::Unknown,
                    ..value
                }
            }
            _ => value,
        }
    }

    /// GEN-3, GEN-7: a generic parameter its requirement states is a
    /// struct, of either kind, or one of listed structs that each have the
    /// member. `getattr_(p, "x")` of one is read in each instance; `p.x`
    /// is not yet (#1452). A parameter with no such requirement keeps the
    /// operator's candidates its requirement may state.
    fn generic_struct(&self, ty: &Type, name: &MemberName) -> bool {
        if !matches!(ty, Type::Parameter { .. } | Type::PackMember { .. }) {
            return false;
        }
        if super::requirements::category_holds(
            self.env.program,
            ty,
            super::requirements::Categories::ANY_STRUCT,
        ) == Some(true)
        {
            return true;
        }
        let Type::Parameter { at, .. } = ty else {
            return false;
        };
        self.finite_domains()
            .memberships()
            .iter()
            .any(|(parameter, choices)| {
                parameter == at
                    && !choices.is_empty()
                    && choices.iter().all(|choice| {
                        matches!(choice, Argument::Type(ty) if self.struct_member(ty, name))
                    })
            })
    }

    /// True when `ty` is a struct with the member `name`, or one whose
    /// member only an instance names.
    fn struct_member(&self, ty: &Type, name: &MemberName) -> bool {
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
            MemberName::Instance => true,
        }
    }

    /// The value and the name a `getattr_` call gives, by position or by
    /// the operator's parameter names (EXPR-2). `None` for any other
    /// shape, which the operator's own reading reports.
    fn member_read_operands(
        &self,
        call: Written<'a>,
        public: &Signature,
    ) -> Option<(Written<'a>, Written<'a>)> {
        if call
            .inputs()
            .iter()
            .any(|input| matches!(input.role, Role::Spread | Role::Configuration(_)))
        {
            return None;
        }
        let entries: Vec<_> = self.supplied(call).collect();
        if entries.len() != 2 {
            return None;
        }
        let mut slots: [Option<Written<'a>>; 2] = [None, None];
        for (position, (label, value)) in entries.into_iter().enumerate() {
            let slot = match label {
                None => position,
                Some(label) => position_of(public, label)?,
            };
            if slots.get(slot)?.is_some() {
                return None;
            }
            slots[slot] = Some(value);
        }
        let [Some(value), Some(name)] = slots else {
            return None;
        };
        Some((value, name))
    }
}

/// The member a constant name reads (GEN-19b).
enum MemberName {
    /// The member's name.
    Field(String),
    /// GEN-8c: a generic value parameter gives it, in each instance.
    Instance,
}

/// The place of the public parameter a named argument gives.
fn position_of(public: &Signature, label: &TokenSite) -> Option<usize> {
    public
        .parameters
        .iter()
        .position(|parameter| parameter.name == label.text.as_ref())
}

/// True when the language reads a member of a value of `ty` itself: a
/// struct's field among them, through a `T?` or a result (ERR-12,
/// ERR-15) and of an `atomic<S>` (TYPE-9).
fn language_member(ty: &Type) -> bool {
    match ty {
        Type::Nullable(inner) | Type::Atomic(inner) => language_member(inner),
        ty => has_members(ty),
    }
}

/// GEN-19e: what a member of a value of `ty` is read of, through a `T?`,
/// a result and an `atomic<S>`.
fn member_owner(ty: &Type) -> Type {
    super::members::index_base_shape(ty).clone()
}

/// True when only an instance says whether the language reads a member of
/// a value of `ty`: a type parameter, itself or through a `T?`.
fn instance_type(ty: &Type) -> bool {
    match ty {
        Type::Nullable(inner) | Type::Atomic(inner) => instance_type(inner),
        ty => matches!(ty, Type::Parameter { .. } | Type::PackMember { .. }),
    }
}
