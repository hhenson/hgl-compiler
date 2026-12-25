//! `getattr_(x, name)` written with a constant name: the member read
//! `x.name` (GEN-19), the name of a field loop's pass among those
//! constants (CTRL-15). And `getitem_(x, k)` of a list, a dictionary or a
//! tuple: the index read `x[k]` (GEN-19d, GEN-19e). Part of the typing
//! pass ([`super`]); the member or the element itself is read as
//! [`super::members`] reads `x.name` or `x[k]`.

use super::Written;
use crate::body::TokenSite;

use super::Typer;
use super::forms::index_collection;
use super::held::held_type;
use super::member_calls::MemberName;
use crate::body::terms::CoreName;
use crate::declared::{agree, same_type};
use crate::hir::{self, DeferredOperator, Expr, ExprKind};
use crate::types::{Argument, CallArguments, ConstantValue, Signature, Type};
use crate::{codes, error};
use hgl_diagnostics::{Category, Location};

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
        let public = self.projection_operator(CoreName::GetAttr, found)?;
        let (value, name) = self.projection_inputs(call, public)?;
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
            // GEN-7: each instance reads the body again, where the name is
            // its value. The read of a generic struct's field is left to the
            // instances by `member_of`.
            if matches!(read, MemberName::Instance(_)) {
                self.results.defer_field_loop();
            }
            let Some([owner, field_type]) = self.written_types(call, callee, public, generics)
            else {
                return Some((ExprKind::Unread, Type::Unknown));
            };
            if !self.owner_as_written(&base, owner.as_ref(), &read, at) {
                return Some((ExprKind::Unread, Type::Unknown));
            }
            let MemberName::Field(field) = read else {
                return Some(self.awaited_member(base, name, at));
            };
            let (kind, ty) = self.member_of(base, &field, at, Some((call.owner, call.used)));
            // GEN-8: V is the type of the field. The read stays as the dot
            // gives it, for its own checks in a hook (TIME-1, FN-16).
            if let Some(written) = field_type
                && !self.is_written(&written, &ty)
            {
                self.written_mismatch(&written, &ty, call.at());
                return Some((ExprKind::Unread, Type::Unknown));
            }
            return Some((kind, ty));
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
        // GEN-8: each instance holds the second to its pass's field.
        let written = self.written_types(call, callee, public, generics);
        if !written.is_some_and(|[owner, _]| {
            let field = MemberName::Instance(ConstantValue::Unknown);
            self.owner_as_written(&base, owner.as_ref(), &field, at)
        }) {
            return Some((ExprKind::Unread, Type::Unknown));
        }
        let ty = match item {
            Some(item) if base.ty == over => item,
            _ => Type::Unknown,
        };
        Some((ExprKind::Unread, ty))
    }

    /// GEN-19d condition 1, GEN-19e condition 5: `getitem_(x, k)` of a list,
    /// a dictionary or a tuple, or of the `T?` or the `result` of one, "binds
    /// as `x[k]` does", whatever candidates are declared. `None` leaves the
    /// call to the operator's candidates (GEN-5): a container of another
    /// type, and one whose type is known only later
    /// ([`Typer::settled_index_read`]).
    pub(super) fn written_index_read(
        &mut self,
        call: Written<'a>,
        named: (usize, &[usize]),
    ) -> Option<(ExprKind, Type)> {
        let (container, key) = self.projection_operands(call, CoreName::GetItem, named)?;
        let base = self.projected(container, |_, ty| indexes(ty))?;
        Some(self.projected_index(base, key, None))
    }

    /// The value a projection reads from, read once to learn its type.
    /// `None`, with the read taken back, where the language has no
    /// projection of that type, as `reads` says.
    fn projected(
        &mut self,
        value: Written<'a>,
        reads: impl FnOnce(&Self, &Type) -> bool,
    ) -> Option<Expr> {
        let mark = self.mark();
        let base = self.projection_base(value);
        if reads(self, &base.ty) {
            return Some(base);
        }
        self.take_back(mark, false);
        None
    }

    /// [`Typer::written_index_read`] of a call `deferred` in a graph, whose
    /// arguments, `arguments`, gained their types in its instance (GEN-7).
    ///
    /// A key that takes its type from its place, `.buy` or `[]`, is read here
    /// as what the container's key is (EXPR-5, EXPR-9). Any other has been
    /// read, and is not read twice.
    pub(super) fn settled_index_read(
        &mut self,
        deferred: &DeferredOperator,
        call: Written<'_>,
        arguments: &[hir::Argument],
    ) -> Option<(ExprKind, Type)> {
        let operator = deferred.identity;
        let named = [operator.declaration];
        let (container, key) =
            self.projection_operands(call, CoreName::GetItem, (operator.module, &named))?;
        let read = |node: Written<'_>| {
            let at = node.at();
            arguments
                .iter()
                .zip(&deferred.contextual)
                .find(|(given, _)| given.value.at == at)
        };
        let base = read(container)?.0.value.clone();
        if !indexes(&base.ty) {
            return None;
        }
        let (given, contextual) = read(key)?;
        let value = (!contextual).then(|| given.value.clone());
        if value.is_none() {
            self.index_instance_locals();
        }
        Some(self.projected_index(base, key, value))
    }

    /// `base[key]`, `value` the key where it has been read.
    fn projected_index(
        &mut self,
        base: Expr,
        key: Written<'_>,
        value: Option<Expr>,
    ) -> (ExprKind, Type) {
        self.index_of(base, key, value)
    }

    /// GEN-8: the C and the V of core's `getattr_<C, V>` that the call
    /// writes, each `None` where it writes none. `None` for arguments of a
    /// wrong number or kind, which are reported.
    fn written_types(
        &mut self,
        call: Written<'a>,
        callee: &TokenSite,
        public: &Signature,
        generics: Option<&CallArguments>,
    ) -> Option<[Option<Type>; 2]> {
        let Some(given) = generics else {
            return Some([None, None]);
        };
        let given = self.explicit_generics(callee, public, &call.retain(), Some(given))?;
        if given.faulty {
            return None;
        }
        let mut types = given.fixed.into_iter().map(|argument| match argument {
            Some(Argument::Type(ty)) => Some(ty),
            _ => None,
        });
        Some([types.next().flatten(), types.next().flatten()])
    }

    /// GEN-8, EXPR-5: whether what the member is read of is a value of the
    /// type `written` for it, which has the member too; reported where not.
    /// GEN-19e: a `T?`, a result and an `atomic<S>` are read as what they
    /// hold.
    fn owner_as_written(
        &mut self,
        base: &Expr,
        written: Option<&Type>,
        name: &MemberName,
        at: Location,
    ) -> bool {
        let Some(written) = written else {
            return true;
        };
        let read = owner_shape(&base.ty);
        if !self.admits(written, &base.ty) && !self.admits(written, read) {
            self.written_mismatch(written, &base.ty, base.at);
            return false;
        }
        // TYPE-5: a struct given as one of its parents has the parent's
        // fields there.
        let shape = owner_shape(written);
        if let MemberName::Field(field) = name
            && matches!(shape, Type::Named { .. })
            && !agree(shape, read)
            && self.struct_member(read, name)
            && !self.struct_member(shape, name)
        {
            self.results.diagnostics.emit(error(
                Category::Name,
                codes::MEMBER_UNKNOWN,
                at,
                format!("`{shape}` has no field `{field}`"),
                "EXPR-7",
            ));
            return false;
        }
        true
    }

    /// True where the field read, of type `ty`, is of the type `written`
    /// for it: the field's own, or the one its value is read as (TYPE-9,
    /// TYPE-11). A result is not converted, so a V that a `V?` or an `f64`
    /// could take is another type.
    fn is_written(&self, written: &Type, ty: &Type) -> bool {
        let held = held_type(self.env.program, ty);
        [ty, &held]
            .into_iter()
            .any(|ty| same_type(written, ty) != Some(false) && self.admits(written, ty))
    }

    /// Reports the type `written` for what is a `ty`, at `at`.
    fn written_mismatch(&mut self, written: &Type, ty: &Type, at: Location) {
        self.results.diagnostics.emit(error(
            Category::Type,
            codes::TYPE_MISMATCH,
            at,
            format!("this is `{ty}`, and the generic argument written for it is `{written}`"),
            "EXPR-5",
        ));
    }

    /// GEN-8c: the member of `base` whose name each instance gives. Of a
    /// struct a hook reads the children of, the read keeps its base, so what
    /// holds of every child is judged where it is declared (TIME-5, FN-16).
    fn awaited_member(&self, base: Expr, name: Written<'_>, at: Location) -> (ExprKind, Type) {
        let kind = if self.modes.hook().is_some() && self.input_of(&base).is_some() {
            ExprKind::DeferredMember {
                base: Box::new(base),
                name: name.text().to_string(),
                at,
                variant_proven: false,
            }
        } else {
            ExprKind::Unread
        };
        (kind, Type::Unknown)
    }

    /// GEN-3, GEN-7: a generic parameter its requirement states is a
    /// struct, of either kind, or one of listed structs that each have the
    /// member. `getattr_(p, "x")` and `p.x` of one are read in each
    /// instance. A parameter with no such requirement keeps the operator's
    /// candidates its requirement may state.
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
}

/// True when brackets of a value of `ty` are the language's own: of a list,
/// a dictionary or a tuple, through a `T?` or a result (GEN-19e) and of an
/// `atomic<S>` (GEN-19d: "structural or atomic").
fn indexes(ty: &Type) -> bool {
    match ty {
        Type::Nullable(inner) | Type::Atomic(inner) | Type::Result { value: inner, .. } => {
            indexes(inner)
        }
        ty => index_collection(ty),
    }
}

/// True when the language reads a member of a value of `ty` itself: a
/// struct's field among them, through a `T?` or a result (ERR-12,
/// ERR-15) and of an `atomic<S>` (TYPE-9).
fn language_member(ty: &Type) -> bool {
    match ty {
        Type::Nullable(inner) | Type::Atomic(inner) => language_member(inner),
        ty => super::members::has_members(ty),
    }
}

/// GEN-19e: what a member of a value of `ty` is read of, through a `T?`,
/// a result and an `atomic<S>`.
fn owner_shape(ty: &Type) -> &Type {
    super::members::index_base_shape(ty)
}

/// True when only an instance says whether the language reads a member of
/// a value of `ty`: a type parameter, itself or through a `T?`.
fn instance_type(ty: &Type) -> bool {
    match ty {
        Type::Nullable(inner) | Type::Atomic(inner) => instance_type(inner),
        ty => matches!(ty, Type::Parameter { .. } | Type::PackMember { .. }),
    }
}
