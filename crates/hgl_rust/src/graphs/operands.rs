//! What a step takes of the run that it is in, in the order of evaluation (EXPR-2). Part of
//! the hgl-rust transpiler. `rebinds` asks it for the connections that are read too late, and
//! `ordinary` for the ordinary arguments that are worked out ahead.
//!
//! ```text
//! less(now, n // m)   --[taken]-->  now, n // m      both arguments
//! now == other        --[taken]-->  now, other
//! ```

use hgl_analyser::Type;
use hgl_lower::selection::Step;
use hgl_lower::wire::{Call, MapOperand, MapSource, Operand, Parts, Selector, Wired};

/// One operand of a step.
pub(super) struct Taken<'s> {
    pub(super) from: &'s Operand,
    /// Whether it is an argument of a call, or what a callback captures: one that can be an
    /// ordinary value with a turn of its own.
    pub(super) argument: bool,
    /// The type of the parameter of an argument, where that is known.
    pub(super) ty: Option<&'s Type>,
}

impl<'s> Taken<'s> {
    fn argument(from: &'s Operand, ty: Option<&'s Type>) -> Self {
        Taken {
            from,
            argument: true,
            ty,
        }
    }
}

impl<'s> From<&'s Operand> for Taken<'s> {
    /// An operand that is no argument.
    fn from(from: &'s Operand) -> Self {
        Taken {
            from,
            argument: false,
            ty: None,
        }
    }
}

/// The operands of `step` in the order of evaluation. One that lowering refused is left out.
pub(super) fn taken(step: &Step) -> Vec<Taken<'_>> {
    let mut found = Vec::new();
    match step {
        Step::Wire(wire) => of_wire(&wire.what, &mut found),
        Step::KeyedMap(map) => {
            for operand in map.operands() {
                match operand {
                    MapOperand::Keys(keys) => {
                        found.extend(keys.binding.from.iter().map(Taken::from));
                    }
                    MapOperand::Input(slot) => {
                        let input = &map.inputs[slot];
                        let from = input.source.operand().into_iter().flatten();
                        found.extend(from.map(|from| Taken {
                            from,
                            argument: matches!(
                                input.source,
                                MapSource::Configured(_) | MapSource::Captured(_)
                            ),
                            ty: Some(&input.ty),
                        }));
                    }
                }
            }
        }
        Step::Reduction(fold) => {
            let mut written: Vec<_> = std::iter::once(&fold.list).chain(&fold.seed).collect();
            written.sort_by_key(|parent| parent.position);
            let written = written.into_iter().map(|parent| &parent.binding);
            let bindings = written.chain(&fold.captures);
            found.extend(bindings.flat_map(|binding| &binding.from).map(Taken::from));
        }
        Step::Selection(selection) => found.push(Taken::from(&selection.key)),
        _ => {}
    }
    found
}

/// Adds the operands of `what` to `found`. A `Result` is an iterator of what it holds, so
/// `flatten` and `extend` pass over a refusal.
fn of_wire<'s>(what: &'s Wired, found: &mut Vec<Taken<'s>>) {
    match what {
        Wired::Call { call, .. } => of_call(call, found),
        Wired::Lifted { lifted, .. } => of_call(&lifted.call, found),
        Wired::Capture { capture, .. } => {
            let restart = capture.restart.iter();
            found.extend(restart.map(|from| Taken::argument(from, None)));
            for input in &capture.inputs {
                let from = input.from.iter();
                found.extend(from.map(|from| Taken::argument(from, Some(&input.ty))));
            }
        }
        Wired::Read { of, other, .. } => {
            let other = other.iter().flatten();
            found.extend(of.iter().chain(other).map(Taken::from));
        }
        Wired::Child { of, by, .. } => {
            found.extend(of.iter().map(Taken::from));
            if let Selector::Followed { key, .. } | Selector::Entry { key, .. } = &**by {
                found.extend(key.iter().map(Taken::from));
            }
        }
        Wired::Made { parts, .. } => of_parts(parts, found),
        Wired::Struct { of, .. }
        | Wired::Alias { of, .. }
        | Wired::View { of, .. }
        | Wired::Unsized { of, .. } => found.extend(of.iter().map(Taken::from)),
        Wired::Captured { capture, .. } => found.push(Taken::from(capture)),
        _ => {}
    }
}

/// The same of a connection put together of `parts`.
fn of_parts<'s>(parts: &'s Parts, found: &mut Vec<Taken<'s>>) {
    match parts {
        Parts::Members(members) => {
            let members = members.iter().flat_map(|member| &member.from);
            found.extend(members.map(Taken::from));
        }
        Parts::Entries(entries) => found.extend(entries.iter().flatten().map(Taken::from)),
        Parts::Keyed(entries) => {
            for (key, entry) in entries {
                found.push(Taken::from(key));
                found.extend(entry.iter().map(Taken::from));
            }
        }
        // EXPR-15. The value is taken first, and then what it is a part of.
        Parts::Replaced { part, .. } | Parts::Compound { part, .. } => {
            found.extend(part.iter().map(Taken::from));
        }
    }
}

/// The same of a call.
fn of_call<'s>(call: &'s Call, found: &mut Vec<Taken<'s>>) {
    for (_, input) in call.evaluation_order() {
        let ty = input.constant.as_ref().map(|(ty, _)| ty);
        found.extend(input.from.iter().map(|from| Taken::argument(from, ty)));
    }
}
