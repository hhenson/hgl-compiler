//! FN-14, FN-17: lower an anonymous call's lexical inputs alongside its written ones.

use hgl_analyser::hir::{AnonymousFunction, Argument, Local, ValueCategory};
use hgl_analyser::{Parameter, Signature};

use crate::work::{Work, note, note_nodes};

/// The helper's parameters are the explicit inputs followed by those
/// supplied from the lexical scope. A graph's scalar capture is taken
/// as a value and a temporal capture as its connection (FN-3, FN-14).
pub fn anonymous_signature(function: &AnonymousFunction) -> Signature {
    let inputs = function.template.parameters.len();
    let parameters = function
        .body
        .locals
        .iter()
        .take(inputs + function.captures.len())
        .enumerate()
        .map(|(index, local)| Parameter {
            configuration: false,
            name: local.name.clone(),
            at: local.at,
            constant: !function.template.value
                && index >= inputs
                && local.category == ValueCategory::Value,
            var: false,
            reference: false,
            ty: local.ty.clone(),
            pack: None,
            pack_bounds: (0, None),
            has_default: false,
        })
        .collect();
    Signature {
        generics: Vec::new(),
        parameters,
        result: function.template.result.clone(),
        reference: function.template.reference,
    }
}

/// The captures as expressions of the caller. A generated lifted node
/// already supplies its own held captures, in the same parameter slots.
pub fn anonymous_arguments(
    locals: &[Local],
    function: &AnonymousFunction,
    arguments: &[Argument],
) -> Option<Vec<Argument>> {
    let first = function.template.parameters.len();
    let mut held = vec![false; function.captures.len()];
    for argument in arguments {
        note(Work::CaptureSlot);
        let capture = argument.parameter.and_then(|slot| slot.checked_sub(first));
        if let Some(held) = capture.and_then(|index| held.get_mut(index)) {
            *held = true;
        }
    }
    for argument in arguments {
        note_nodes(Work::CopiedArgument, &argument.value);
    }
    let mut bound = arguments.to_vec();
    for (index, (&capture, held)) in function.captures.iter().zip(held).enumerate() {
        if held {
            continue;
        }
        let local = locals.get(capture)?;
        bound.push(Argument {
            parameter: Some(first + index),
            pack: None,
            value: function.capture_value(index, local, function.at),
        });
    }
    Some(bound)
}
