//! Print the child selections and structural ports in a graph run.
//! Lowering chose the selector and put each conversion before its use.

use hgl_analyser::Type;
use hgl_diagnostics::Location;
use hgl_lower::reasons::{WIRE_CHILD, WIRE_PLACE};
use hgl_lower::types::fixed_list_size;
use hgl_lower::wire::{Follow, Operand, Parts, Selector, Unwritten, Wire};

use super::{Emitter, Printer, Scope, WIRING, reasons, runtime};

impl Printer<'_> {
    /// EXPR-7, TYPE-9: check the target's parent form before taking the
    /// inputs. An unsupported child is diagnosed at the selection.
    pub(super) fn child(
        &mut self,
        emitter: &mut Emitter,
        scope: &mut Scope,
        wire: &Wire,
        parent: &Type,
        of: &Result<Operand, Unwritten>,
        by: &Selector,
    ) -> String {
        let at = wire.at;
        if matches!(parent, Type::List { .. }) && !emitter.list_parent(parent) {
            return emitter.missing_reason(at, &WIRE_CHILD);
        }
        let ns = runtime::NAMESPACE;
        let (key, node, label) = match by {
            Selector::Member {
                index,
                ty,
                save_parent,
            } => {
                return emitter
                    .member_port(scope, self, parent, of, *index, ty, at, *save_parent)
                    .unwrap_or_else(|| {
                        let reason = if matches!(parent, Type::Tuple(_)) {
                            &WIRE_CHILD
                        } else {
                            &reasons::FIELD_PORT
                        };
                        emitter.missing_reason(at, reason)
                    });
            }
            Selector::At(index) => {
                let port = self.projection_parent(emitter, scope, of);
                if wire.sequenced {
                    let held = Self::hold(emitter, scope, "list", "auto", port);
                    let index = emitter.expression(scope, index);
                    let at = Self::hold(emitter, scope, "index", "::hgraph::Int", index);
                    return format!("::{ns}::element_port({held}, {at})");
                }
                let index = emitter.expression(scope, index);
                return format!("::{ns}::element_port({port}, {index})");
            }
            Selector::Followed {
                key,
                at: key_at,
                by,
            } => match by {
                Follow::Position => {
                    // The runtime only supports a live index into a fixed list.
                    if let Type::List { size, .. } = parent
                        && fixed_list_size(size.as_ref()).is_none()
                    {
                        return emitter.missing_reason(*key_at, &reasons::LIVE_LIST_INDEX);
                    }
                    (key, None, "list")
                }
                Follow::Offset(index) => {
                    let Some(node) = emitter.selected_element(at, parent, index, *key_at) else {
                        return emitter.missing_reason(at, &WIRE_CHILD);
                    };
                    (key, Some(node), "list")
                }
                Follow::Key => {
                    let node = match parent {
                        Type::Dict { key: named, .. } => {
                            emitter.selected_entry(at, parent, (&**named, *key_at))
                        }
                        _ => None,
                    };
                    let Some(node) = node else {
                        return emitter.missing_reason(at, &WIRE_CHILD);
                    };
                    (key, Some(node), "dictionary")
                }
            },
        };
        // EXPR-2: hold the parent before evaluating a dependent selector.
        let port = self.projection_parent(emitter, scope, of);
        let port = if wire.sequenced && !matches!(of, Ok(Operand::Temp { .. })) {
            Self::hold(emitter, scope, label, "auto", port)
        } else {
            port
        };
        let key = self.supply(emitter, scope, key);
        match node {
            Some((name, element)) => {
                format!("::hgraph::wire<{name}>({WIRING}, {port}, {key}).as<{element}>()")
            }
            None => format!("::{ns}::element_port({port}, {key})"),
        }
    }

    /// EXPR-9, EXPR-15: each entry or changed member owns one producer.
    pub(super) fn made(
        &mut self,
        emitter: &mut Emitter,
        scope: &mut Scope,
        at: Location,
        ty: &Type,
        parts: &Parts,
    ) -> String {
        let ns = runtime::NAMESPACE;
        let replace = |parent: String, index, part: String| {
            format!("::{ns}::replaced_field<{index}>({parent}, {part})")
        };
        match parts {
            Parts::Compound { parents, part } => {
                let part = self.supply(emitter, scope, part);
                std::mem::take(&mut self.saved)
                    .write_back(parents.len(), part, replace)
                    .unwrap_or_else(|| {
                        // NATIVE-7: a refused call can skip all inputs. Only
                        // report the write if a parent itself disallows it.
                        if parents.iter().all(|ty| emitter.structural_parent(ty)) {
                            "0".into()
                        } else {
                            emitter.missing_reason(at, &WIRE_PLACE)
                        }
                    })
            }
            Parts::Entries(entries) => emitter.list_literal_port(scope, self, at, ty, entries),
            Parts::Replaced { place, part } => {
                // GEN-21e.2: even an ordinary choice can rebind the root.
                let written = self.supply(emitter, scope, part);
                let part = if matches!(part, Ok(Operand::Hir { .. })) {
                    Self::hold(emitter, scope, "part", "auto", written)
                } else {
                    written
                };
                let place = match place {
                    Ok(place) => place,
                    Err(error) => return emitter.unwritten_wire(error),
                };
                // GEN-21e.2: an unsupported parent stops the replacement
                // before we need the selected root or its index (EXPR-7).
                if !emitter.structural_parent(ty)
                    || place
                        .path
                        .iter()
                        .any(|(_, parent)| !emitter.structural_parent(parent))
                {
                    return emitter.missing_reason(at, &WIRE_PLACE);
                }
                let root = self
                    .operand(emitter, scope, &place.root)
                    .unwrap_or_else(|| "0".into());
                // GEN-21e.2: keep each intermediate parent for writeback.
                place
                    .rebuild(
                        root,
                        part,
                        |parent, index, _| {
                            Some(Self::hold(
                                emitter,
                                scope,
                                "parent",
                                "auto",
                                format!("::{ns}::field_port<{index}>({parent})"),
                            ))
                        },
                        replace,
                    )
                    .unwrap_or_else(|| emitter.missing_reason(at, &WIRE_PLACE))
            }
        }
    }
}
