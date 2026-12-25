//! `getattr_(x, name)` written with a constant name: the member read
//! `x.name` (GEN-19), the name of a field loop's pass among those
//! constants (CTRL-15). And `getitem_(x, k)` of a list, a dictionary or a
//! tuple: the index read `x[k]` (GEN-19d, GEN-19e). Part of the typing
//! pass ([`super`]); the member or the element itself is read as
//! [`super::members`] reads `x.name` or `x[k]`.

use super::Written;
use crate::body::{
    TokenSite,
    terms::{CoreName, Role},
};

use super::Typer;
use super::forms::index_collection;
use crate::hir::{self, DeferredOperator, Expr, ExprKind};
use crate::program::DeclarationKind;

use crate::types::{ConstantValue, Detail, Scalar, Signature, Type};

impl<'a> Typer<'a> {
    /// GEN-19: "`getattr_(x, name)` written with a name that is a
    /// constant (CTRL-15) is the read `x.name` and binds as that read
    /// does." The call names core's `getattr_` with its two arguments, and
    /// the name is a `str` constant: a literal, a constant, or the name a
    /// field loop's pass binds.
    ///
    /// `None` leaves the call to the operator's candidates (GEN-5): a name
    /// that is not a constant, and a value whose type has no member the
    /// language reads, which a program's own candidate can serve.
    pub(super) fn constant_member_read(
        &mut self,
        call: Written<'a>,
        (module, declarations): (usize, &[usize]),
    ) -> Option<(ExprKind, Type)> {
        let (value, name) =
            self.projection_operands(call, CoreName::GetAttr, (module, declarations))?;
        let at = name.at();
        if let Ok(ConstantValue::Str(field)) =
            self.read_value(name, Some(&Type::Scalar(Scalar::Str)))
        {
            // The value is read once to learn its type. The read is
            // taken back when the language has no member of it to read.
            let read = |typer: &Self, ty: &Type| language_member(ty) || typer.generic_struct(ty);
            if let Some(base) = self.projected(value, read) {
                // GEN-7: of a generic struct each instance reads the body
                // again, where the member is the field of its own struct.
                if !language_member(&base.ty) {
                    self.results.defer_field_loop();
                }
                return Some(self.member_of(base, &field, at));
            }
            return None;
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

    /// GEN-3, GEN-7: a generic parameter its requirement states is a
    /// struct, of either kind. `getattr_(p, "x")` of one is read in each
    /// instance; `p.x` is not yet (#1452). A parameter with no such
    /// requirement keeps the operator's candidates its requirement may
    /// state.
    fn generic_struct(&self, ty: &Type) -> bool {
        matches!(ty, Type::Parameter { .. } | Type::PackMember { .. })
            && super::requirements::category_holds(
                self.env.program,
                ty,
                super::requirements::Categories::ANY_STRUCT,
            ) == Some(true)
    }

    /// The value and the name or the key that a call of core's `identity`
    /// gives, by position or by the operator's parameter names (EXPR-2).
    /// `None` for a call of anything else, and for any other shape, which
    /// the operator's own reading reports.
    fn projection_operands<'b>(
        &self,
        call: Written<'b>,
        identity: CoreName,
        (module, declarations): (usize, &[usize]),
    ) -> Option<(Written<'b>, Written<'b>)> {
        let program = self.env.program;
        if Some(module) != program.core() {
            return None;
        }
        let declaration = declarations.iter().copied().find(|&declaration| {
            let declared = &program.modules[module].declarations[declaration];
            declared.kind == DeclarationKind::Operator && declared.name == identity.identity()
        })?;
        let Some(Detail::Callable(public)) = program.modules[module].details.get(declaration)
        else {
            return None;
        };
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
        let mut slots: [Option<Written<'b>>; 2] = [None, None];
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

/// The place of the public parameter a named argument gives.
fn position_of(public: &Signature, label: &TokenSite) -> Option<usize> {
    public
        .parameters
        .iter()
        .position(|parameter| parameter.name == label.text.as_ref())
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
