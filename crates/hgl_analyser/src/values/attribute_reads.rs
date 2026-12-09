//! `getattr_(x, name)` written with a constant name: the member read
//! `x.name` (GEN-19), the name of a field loop's pass among those
//! constants (CTRL-15). Part of the typing pass ([`super`]); the member
//! itself is read as [`super::members`] reads `x.name`.

use hgl_parser::{SyntaxKind, SyntaxNode, SyntaxToken};

use super::Typer;
use super::members::has_members;
use crate::hir::ExprKind;
use crate::program::DeclarationKind;
use crate::syntax::ungrouped;
use crate::types::{ConstantValue, Detail, Scalar, Signature, Type};

/// The name of core's identity for a member read (GEN-19).
const GETATTR: &str = "getattr_";

impl Typer<'_> {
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
        list: &SyntaxNode,
        (module, declarations): (usize, &[usize]),
    ) -> Option<(ExprKind, Type)> {
        let program = self.env.program;
        if Some(module) != program.core() {
            return None;
        }
        let declaration = declarations.iter().copied().find(|&declaration| {
            let declared = &program.modules[module].declarations[declaration];
            declared.kind == DeclarationKind::Operator && declared.name == GETATTR
        })?;
        let Some(Detail::Callable(public)) = program.modules[module].details.get(declaration)
        else {
            return None;
        };
        let (value, name) = self.member_read_operands(list, public)?;
        let at = self.at(&name);
        if let Ok(ConstantValue::Str(field)) =
            self.read_constant(&name, Some(&Type::Scalar(Scalar::Str)))
        {
            // The value is read once to learn its type. The read is
            // taken back when the language has no member of it to read.
            let mark = self.mark();
            let base = self.expression(&value, None);
            if language_member(&base.ty) {
                return Some(self.member_of(base, &field, at));
            }
            if self.generic_struct(&base.ty) {
                // GEN-7: each instance reads the body again, where the
                // member is the field of its own struct.
                self.results.defer_field_loop();
                return Some(self.member_of(base, &field, at));
            }
            self.take_back(mark, false);
            return None;
        }
        // CTRL-15, GEN-7: in a generic body the loop's passes are composed
        // only in each instance, which reads the name as its constant. Here
        // the read of the value looped over is that pass's field value.
        let local = self.local_of(&ungrouped(name))?;
        let (over, item) = self
            .flow
            .field_names
            .iter()
            .find(|(bound, ..)| *bound == local)
            .map(|(_, over, item)| (over.clone(), item.clone()))?;
        let base = self.expression(&value, None);
        let ty = match item {
            Some(item) if base.ty == over => item,
            _ => Type::Unknown,
        };
        Some((ExprKind::Unread, ty))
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

    /// The value and the name a `getattr_` call gives, by position or by
    /// the operator's parameter names (EXPR-2). `None` for any other
    /// shape, which the operator's own reading reports.
    fn member_read_operands(
        &self,
        list: &SyntaxNode,
        public: &Signature,
    ) -> Option<(SyntaxNode, SyntaxNode)> {
        if list
            .children()
            .any(|argument| argument.kind() == SyntaxKind::PackSpreadArg)
        {
            return None;
        }
        let entries = self.call_entries(list);
        if entries.len() != 2 || entries.iter().any(|(brace, ..)| *brace) {
            return None;
        }
        let mut slots: [Option<SyntaxNode>; 2] = [None, None];
        for (position, (_, label, value)) in entries.into_iter().enumerate() {
            let slot = match label {
                None => position,
                Some(label) => position_of(public, &label)?,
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
fn position_of(public: &Signature, label: &SyntaxToken) -> Option<usize> {
    public
        .parameters
        .iter()
        .position(|parameter| parameter.name == label.text())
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
