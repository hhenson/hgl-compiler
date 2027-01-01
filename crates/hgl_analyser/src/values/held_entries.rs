//! An inferred `let` that holds a whole entry of a pack of temporal inputs,
//! `let v = d[0]`. Part of the typing pass ([`super`]), beside the readers of
//! children, endpoints and members.
//!
//! ERR-14: such a `let` "holds the endpoint", so nothing is read there. FN-19:
//! the entry is one input of the node, so the local is one under another name
//! ([`Typer::is_temporal_input`]), with the type the entry is declared with.
//! Each use is judged as the same use of the entry, and a guard on either name
//! holds for both. A null or tag test proves its fact of the name it tested
//! alone (ERR-3, ERR-12), which is why the local stays one of its own. Where
//! the packs become inputs ([`crate::pack_slots`]), its uses are those of the
//! entry's input.

use hgl_diagnostics::Location;

use super::read_state::{ChildOrigin, EntryKey};
use super::{SourceUse, Typer, Written};
use crate::hir::{
    Expr, ExprKind, Held, Local, LocalId, PackKey, Stmt, ValueCategory, walk_statements_mut,
};
use crate::types::Type;
use crate::values::operands::SourceOperands;

/// A read of a held entry, as its admission is asked.
pub(super) struct EntryRead {
    /// The pack.
    pub(super) pack: LocalId,
    /// The entry. `None` where only the instance says which it is.
    pub(super) key: Option<EntryKey>,
    /// How a report names it, as the guard that it asks for does.
    pub(super) name: String,
}

impl Typer<'_> {
    /// The pack parameter whose entry the `let` `local` holds.
    pub(super) fn entry_pack(&self, local: LocalId) -> Option<LocalId> {
        match self.flow.locals().get(local)?.holds.as_ref()? {
            Held::Entry(entry) => self.flow.declared().get(&entry.pack).copied(),
            Held::Input(_) | Held::Child => None,
        }
    }

    /// The `let` that `node` names, where it holds a pack entry.
    pub(super) fn held_entry_named(&self, node: &SourceUse) -> Option<LocalId> {
        let local = node.is_name().then(|| self.source_local(node)).flatten()?;
        self.entry_pack(local).map(|_| local)
    }

    /// The identity of the entry that `node` names by its `let`.
    pub(super) fn held_entry_origin(&self, node: Written<'_>) -> Option<&ChildOrigin> {
        let local = self.local_use(node)?;
        self.entry_pack(local)?;
        self.flow.bound_children().get(&local)
    }

    /// The entry that the `let` `local` holds, named as an endpoint at `at` and
    /// not read. Before an instance fits the pack it is the selection that the
    /// `let` was given, which is where its key is found again.
    pub(super) fn entry_endpoint(&self, local: LocalId, at: Location) -> Option<Expr> {
        let pack = self.entry_pack(local)?;
        let binding = &self.flow.locals()[local];
        let Some(Held::Entry(held)) = &binding.holds else {
            return None;
        };
        let (kind, at) = match &held.key {
            Some(key) => (entry_kind(pack, key), at),
            None => (ExprKind::DeferredPackRead, held.at),
        };
        Some(Expr {
            kind,
            ty: binding.ty.clone(),
            at,
            category: ValueCategory::Unsettled,
            widened: false,
        })
    }

    /// The read of the entry that `local` holds, for its admission.
    pub(super) fn entry_read(&self, local: LocalId) -> Option<EntryRead> {
        let pack = self.entry_pack(local)?;
        let key = (self.flow.bound_children().get(&local))
            .and_then(|origin| origin.entry.clone())
            .filter(|key| !matches!(key, EntryKey::Parameter(_) | EntryKey::Sliced));
        let of = &self.flow.locals()[pack].name;
        let name = match &key {
            Some(EntryKey::Key(PackKey::Position(position))) => format!("{of}[{position}]"),
            Some(EntryKey::Key(PackKey::Name(entry))) => format!("{of}[\"{entry}\"]"),
            Some(EntryKey::FromEnd(position)) => format!("{of}[-{position}]"),
            _ => self.flow.locals()[local].name.clone(),
        };
        Some(EntryRead { pack, key, name })
    }

    /// Whether `statement` is a `let` of an entry that the instance knows. Each
    /// use is one of the entry itself, so no statement stands for the `let`.
    pub(super) fn holds_fitted_entry(&self, statement: &Stmt) -> bool {
        matches!(statement, Stmt::Declare { local, .. }
            if matches!(&self.flow.locals()[*local].holds,
                Some(Held::Entry(held)) if held.key.is_some()))
    }
}

/// The read of the entry `key` of a pack of temporal inputs.
fn entry_kind(pack: LocalId, key: &PackKey) -> ExprKind {
    ExprKind::PackEntry {
        pack,
        key: key.clone(),
        ordinary: false,
    }
}

/// Reads each name in `statements` that holds a pack entry as that entry. An
/// anonymous function captures the entry (FN-14), whichever name reads it, so
/// that a guard by one name and a read by the other ask one capture.
pub(super) fn read_held_entries(statements: &mut [Stmt], locals: &[Local]) {
    let entry = |local: LocalId| {
        let Some(Held::Entry(held)) = &locals[local].holds else {
            return None;
        };
        let pack = locals.iter().position(|pack| pack.at == held.pack)?;
        Some(entry_kind(pack, held.key.as_ref()?))
    };
    walk_statements_mut(statements, &mut |value| match value.kind {
        ExprKind::Local(local) => {
            if let Some(kind) = entry(local) {
                value.kind = kind;
            }
        }
        // ERR-12: the entry is read as it is declared, and then as the payload
        // a test of the name has proved.
        ExprKind::Narrowed(local) => {
            if let Some(kind) = entry(local) {
                value.kind = ExprKind::PresentChild(Box::new(Expr {
                    kind,
                    ty: Type::Nullable(Box::new(value.ty.clone())),
                    ..value.clone()
                }));
            }
        }
        _ => {}
    });
}
