//! Concrete parameter lists for instances with packs or function
//! parameters (FN-8, GEN-10, FN-17), as the analyser's monomorphisation
//! pass gives them ([`hgl_analyser::pack_slots`]). A configuration
//! parameter keeps its own slot, as the separator does when Core's
//! `join` pieces are expanded (FN-18, OPS-11).

pub(crate) use hgl_analyser::pack_slots::{Captures, Slot};

use hgl_analyser::hir::{Body, Local, ValueCategory};
use hgl_analyser::{LocalKind, Signature};

/// `signature` with each entry of `captures` a parameter of its own, for a
/// declaration that has no HGL body to expand with it. The slots are `None`
/// where nothing is expanded.
pub(crate) fn expanded(
    mut signature: Signature,
    captures: Captures,
) -> (Signature, Option<Vec<Slot>>) {
    // Expansion renumbers a body's locals. Here they are the parameters alone.
    let mut body = Body {
        locals: signature
            .parameters
            .iter()
            .map(|parameter| Local {
                at: parameter.at,
                name: parameter.name.clone(),
                kind: LocalKind::Parameter,
                ty: parameter.ty.clone(),
                category: ValueCategory::Value,
                holds: None,
            })
            .collect(),
        statements: Vec::new(),
    };
    let (slots, _) = captures.expand(&mut signature, &mut body);
    (signature, slots)
}
