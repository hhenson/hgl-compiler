//! What the types that a call binds may be in the ordinary positions of its
//! callee's signature (GEN-1a, FN-1, TYPE-12).

use super::*;
use crate::values::held::{
    connection_in_ordinary, hidden_window_rejection, temporal_ordinary_position_rejection,
};

impl<'a> Typer<'a> {
    /// GEN-1a, FN-1 and TYPE-12: a type that stands in an ordinary position
    /// of a function is an ordinary value type, which a window and an
    /// `atomic` are not. All of a value function's positions are ordinary,
    /// but a native endpoint's payload, and those of a `const fn` that any
    /// function takes. Temporal signatures also have ordinary positions,
    /// such as const inputs and atomic payloads, and restrict ref marks.
    pub(super) fn check_generic_positions<'g>(
        &mut self,
        (name, value): (&str, bool),
        at: Location,
        signature: &Signature,
        (arguments, packs): (
            impl Iterator<Item = Option<&'g Argument>> + Clone,
            &[hir::TypePackArgument],
        ),
    ) {
        // Keep the other type slots symbolic so a rejection is attributed
        // to this pack. Its member keys still need their resolved values.
        let constants: Vec<_> = signature
            .generics
            .iter()
            .zip(arguments.clone())
            .filter_map(|(generic, argument)| match argument {
                Some(argument @ Argument::Constant(_)) => Some((generic.at, argument)),
                _ => None,
            })
            .collect();
        let inputs = || signature.parameters.iter().map(|parameter| &parameter.ty);
        for (index, (generic, found)) in signature.generics.iter().zip(arguments).enumerate() {
            let pack = packs.iter().find(|pack| pack.parameter == index);
            let given = match (pack, found) {
                (Some(pack), _) if !pack.types.is_empty() => None,
                (None, Some(given @ Argument::Type(_))) => Some(given),
                _ => continue,
            };
            let pack_types =
                pack.map(|pack| PackTypes::new(&signature.generics, std::slice::from_ref(pack)));
            let program = self.env.program;
            let substitute = |position: &Type| {
                if matches!(position, Type::Endpoint(_)) || !mentions(position, &[generic.at]) {
                    return None;
                }
                Some(if let Some(given) = given {
                    substitute_within(position, &[(generic.at, given)])
                } else if let Some(pack_types) = &pack_types {
                    // A bare variadic parameter spreads just as it does in a tuple.
                    pack_types
                        .project_known(&Type::Tuple(vec![position.clone()]), &constants, &[])
                        .0
                } else {
                    return None;
                })
            };
            let unfit = |position: &Type| {
                substitute(position).is_some_and(|placed| {
                    connection_in_ordinary(program, &placed)
                        || placed.any_part(&|part| matches!(part, Type::Signal), &|_| false)
                })
            };
            let rule = if value {
                inputs()
                    .chain(&signature.result)
                    .any(unfit)
                    .then_some("FN-1")
            } else {
                temporal_ordinary_position_rejection(signature, true, &unfit)
            };
            let rule = match rule {
                Some(rule) => Some(rule),
                None => match hidden_window_rejection(program, signature, value, &substitute) {
                    Ok(rule) => rule,
                    Err(_) => {
                        self.results
                            .diagnostics
                            .emit(crate::key_types::storage_limit(program, at));
                        return;
                    }
                },
            };
            let Some(rule) = rule else {
                // GEN-1a, FN-16: the mark applies to the whole resolved
                // type. A ref result can be no window, and a ref input
                // can be neither a window nor a signal.
                let invalid_ref = |position: &Type, input| {
                    let forbidden =
                        |ty: &Type| crate::values::instance_types::invalid_ref_target(ty, input);
                    !forbidden(position)
                        && substitute(position).is_some_and(|ty| {
                            if let (Some(_), Type::Tuple(entries)) = (&pack_types, &ty) {
                                entries.iter().any(forbidden)
                            } else {
                                forbidden(&ty)
                            }
                        })
                };
                if !value
                    && (signature
                        .parameters
                        .iter()
                        .any(|parameter| parameter.reference && invalid_ref(&parameter.ty, true))
                        || signature.reference
                            && signature
                                .result
                                .iter()
                                .any(|result| invalid_ref(result, false)))
                {
                    self.results.diagnostics.emit(
                        crate::values::instance_types::ref_position_error(
                            at,
                            format!("this call binds `{}` of `{name}` to a type", generic.name),
                        ),
                    );
                }
                continue;
            };
            let problem = match given {
                Some(Argument::Type(ty)) => format!("`{ty}` is not an ordinary value type"),
                _ => "a pack member is not an ordinary value type".to_string(),
            };
            self.results.diagnostics.emit(
                error(
                    Category::Type,
                    codes::TYPE_NOT_ORDINARY,
                    at,
                    format!(
                        "{problem}, and the `{}` of the {}`{name}` stands for it here",
                        generic.name,
                        if value {
                            "value function "
                        } else {
                            "temporal declaration "
                        },
                    ),
                    rule,
                )
                .with_note(
                    "this occurrence of the generic parameter requires an ordinary value type",
                ),
            );
        }
    }
}
