//! The words of a call: what is given, what is wanted, and by what key (GEN-5, FN-17).

use crate::hir::{Expr, ExprKind};
use crate::near_names::among_names;
use crate::program_tables::{Given, Key, LiftedPlace, Selecting};
use crate::types::{Argument, Constant, GenericKind, GenericParameter, Pack, Signature, Type};
use crate::values::SourceUse;
use easy_ext::ext;
use hgl_diagnostics::Among;
use std::collections::HashSet;

/// What an argument of a call is given to in a candidate.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Place {
    /// The parameter at this position of the candidate's.
    Parameter(usize),
    /// The parameter and position in a pack (FN-8, GEN-10).
    Pack(usize, usize),
    /// The generic value parameter at this position of the candidate's
    /// generic parameters: an option that selects (GEN-6).
    Generic(usize),
    /// An operator-wide generic value, already checked and used for
    /// the requested type, which this candidate does not redeclare.
    OperatorGeneric,
}

/// What a call asks of a candidate's result (GEN-5: "the requested
/// output before inputs").
pub(super) struct Wanted<'w> {
    /// GEN-32, FN-19. The caller's whole named pack, before expansion.
    pub(super) named_spread: Option<hgl_diagnostics::Location>,
    /// The type the call's place expects, or the one the call's generic
    /// arguments make of the operator's result.
    pub(super) place: Option<&'w Type>,
    /// The types the operator's own requirement admits for its result,
    /// when it states them and they are known: for
    /// `operator convert<T, V, O>(value: V) -> O
    ///     requires O in {T, result<T, error>}`
    /// called as `convert<f64>(count)`, an `f64` and a
    /// `result<f64, error>`.
    pub(super) among: Option<Vec<Type>>,
    /// True where `place` is the type the call writes for an operator's
    /// result that is its type parameter and nothing more, which a
    /// candidate is given whole (GEN-8; see `infer_from_place`).
    pub(super) explicit_result: bool,
    /// The parameter of a value function that takes the call's result as
    /// lifting passes it (GEN-5c, condition 6), where `place` is not what the
    /// call writes. `place` is `None` beside it where the call leaves its
    /// result's parameter open (GEN-11a, condition 2).
    pub(super) lifted: Option<LiftedPlace>,
    /// What the call writes for each of the operator's generic parameters,
    /// a pack's types as a tuple (GEN-8b): its requirement may name one that
    /// neither its result nor an input does (GEN-3).
    pub(super) said: Option<&'w [Option<Argument>]>,
    /// The exact signature and options of an explicit operator callback (FN-17).
    pub(super) callback: Option<CallbackRequest<'w>>,
}

impl Wanted<'_> {
    /// GEN-5c.5: whether the operator's listed results admit this result.
    pub(super) fn lists_result(&self, result: Option<&Type>) -> bool {
        self.among
            .as_ref()
            .is_none_or(|among| result.is_some_and(|result| among.contains(result)))
    }

    /// What the place says of the call's own result. GEN-5c condition 6: one
    /// that lifting serves says only what it binds of the connection.
    pub(super) fn place_of_result(&self) -> Option<&Type> {
        match &self.lifted {
            Some(lifted) => Some(&lifted.known),
            None => self.place,
        }
    }
}

/// A callback must have the template's actual types before ranking (FN-17).
#[derive(Clone, Copy)]
pub(super) struct CallbackRequest<'w> {
    /// The operator's compile-time options taken by a candidate that uses them.
    pub(super) values: &'w [CallbackOption<'w>],
    /// A reflected callback can leave these parameters for its caller (FN-8).
    pub(super) reflected: Option<&'w [&'w str]>,
    /// The function type's result is one nothing has resolved, and admits
    /// none: a candidate that gives a result and one that gives none both
    /// fit, and no place is asked of either (FN-17c, condition 2).
    pub(super) open_result: bool,
    /// Result shapes that the enclosing call independently established (GEN-3).
    pub(super) result_shapes: &'w [&'w Type],
    /// Enclosing requirements that can be checked with the chosen result (GEN-3).
    pub(super) result_requirements: &'w [ResultRequirement],
    /// Prefer a proven receiver in the first complete reflected trial (GEN-3).
    pub(super) require_receiver_proof: bool,
    /// The original expressions in the enclosing call's dependent pack (GEN-17).
    pub(super) supplied: &'w [(Option<&'w str>, &'w Expr)],
    /// Other known static arguments the receiving declarations query (GEN-18).
    pub(super) law_inputs: &'w [CallbackLawInput],
}

/// A public option that a candidate may take under the same name.
pub(super) struct CallbackOption<'w> {
    /// Its name in the public operator and its candidates.
    pub(super) name: &'w str,
    /// Its value as read for the public operator.
    pub(super) value: &'w Constant,
    /// The resolved type of the operator's value parameter.
    pub(super) ty: Type,
    /// The expression, if available, that gave the public option its value.
    pub(super) source: CallbackOptionSource<'w>,
}

/// Where an explicit callback's public option gets its value (GEN-8).
pub(super) enum CallbackOptionSource<'w> {
    /// A value written at the reference.
    Written(SourceUse),
    /// The operator's default, read in the file that declares it.
    Default {
        node: SourceUse,
        generics: &'w [GenericParameter],
        arguments: &'w [Argument],
    },
    /// A value inferred from the callback's template.
    Resolved,
}

/// The result type and known bindings of one receiving declaration.
pub(super) struct ResultRequirement {
    pub(super) declaration: (usize, usize),
    pub(super) known: Vec<Option<Argument>>,
    pub(super) defaulted: Vec<usize>,
}

/// A known static sibling of a reflected callback, by receiving declaration and slot.
pub(super) struct CallbackLawInput {
    pub(super) receiver: (usize, usize),
    pub(super) slot: usize,
    pub(super) value: CallbackLawValue,
}

/// What is known of the sibling: its value, that it is an anonymous function,
/// or the name written for it.
pub(super) enum CallbackLawValue {
    Static(Box<Expr>),
    Anonymous,
    Named(SourceUse),
}

/// What a key of a call names.
#[ext(CallKeys)]
impl Key {
    /// The index of a public parameter, if this entry names one.
    pub(super) fn public_parameter(&self, signature: &Signature) -> Option<usize> {
        match self {
            Self::Callback(_) | Self::Generic(_) => None,
            Self::ForwardedPosition(index) => *index,
            Self::Position(position) => signature
                .positional_parameters()
                .nth(*position)
                .map(|(index, _)| index),
            Self::Name(name) | Self::Brace(name) | Self::Configuration(name) => {
                let configuration = matches!(self, Self::Configuration(_));
                signature.parameters.iter().position(|parameter| {
                    parameter.configuration == configuration
                        && parameter.pack.is_none()
                        && parameter.name == *name
                })
            }
        }
    }

    /// FN-8, GEN-2: a fixed parameter or the homogeneous pack whose
    /// element type supplies this argument's place.
    pub(super) fn input_parameter(&self, signature: &Signature) -> Option<usize> {
        self.public_parameter(signature).or_else(|| {
            let kind = match self {
                Key::Position(_) => Pack::Positional,
                Key::Name(_) => Pack::Named,
                _ => return None,
            };
            signature.parameters.iter().position(|parameter| {
                parameter.pack == Some(kind) && parameter.type_pack(&signature.generics).is_none()
            })
        })
    }

    /// The name written in either argument list.
    pub(super) fn name(&self) -> Option<&str> {
        match self {
            Self::Position(_) | Self::ForwardedPosition(_) => None,
            Self::Name(name)
            | Self::Callback(name)
            | Self::Brace(name)
            | Self::Configuration(name)
            | Self::Generic(name) => Some(name),
        }
    }

    /// A braced entry prefers a configuration parameter of this candidate
    /// (EXPR-10). Otherwise a public name maps to its candidate slot, and
    /// a candidate-only option uses its own name (GEN-6).
    pub(super) fn named_candidate_parameter(
        &self,
        signature: &Signature,
        public: &Signature,
        mapping: &[usize],
    ) -> Option<usize> {
        let name = match self {
            Self::Name(name) | Self::Brace(name) | Self::Configuration(name) => name,
            _ => return None,
        };
        if matches!(self, Self::Configuration(_))
            && let Some(index) = signature
                .parameters
                .iter()
                .position(|parameter| parameter.configuration && parameter.name == *name)
        {
            return Some(index);
        }
        let matches = |parameter: &crate::types::Parameter| {
            !parameter.configuration && parameter.pack.is_none() && parameter.name == *name
        };
        public
            .parameters
            .iter()
            .position(matches)
            .map(|index| mapping[index])
            .or_else(|| {
                signature
                    .parameters
                    .iter()
                    .enumerate()
                    .find(|(index, option)| !mapping.contains(index) && matches(option))
                    .map(|(index, _)| index)
            })
    }

    /// The index of this option in a signature's generic value parameters.
    pub(super) fn generic_parameter(&self, signature: &Signature) -> Option<usize> {
        let Self::Generic(name) = self else {
            return None;
        };
        signature.generics.iter().position(|generic| {
            matches!(generic.kind, GenericKind::Value(_) | GenericKind::Plain)
                && generic.name == *name
        })
    }

    /// True for an entry in the call's braces (EXPR-10).
    pub(super) fn braced(&self) -> bool {
        matches!(self, Self::Brace(_) | Self::Configuration(_))
    }
}

/// What a call gives a parameter, by its terms.
#[ext(GivenTerms)]
impl Given {
    /// An operand of a symbol, which is read before the symbol's
    /// candidates are: in the place `position`, with the value it has.
    pub(super) fn read(position: usize, node: SourceUse, value: Expr) -> Given {
        Given {
            node: Some(node),
            ..Self::witness(Key::Position(position), value)
        }
    }

    /// True for a checked child read as it is, which neither its place nor the
    /// call typed (TIME-1).
    pub(super) fn reads_child(&self) -> bool {
        !self.by_place
            && self.explicit.is_none()
            && matches!(
                self.value.kind,
                ExprKind::CheckedChild { result: false, .. }
            )
    }

    /// GEN-6: a local with the supplied type and no source expression.
    pub(super) fn witness(key: Key, value: Expr) -> Given {
        Given {
            key,
            node: None,
            constant: None,
            by_place: false,
            alone: None,
            by_function: false,
            type_evidence: true,
            gives_on: None,
            dependent_callback: None,
            value,
            explicit: None,
            retried: false,
            spelled: None,
            symbolic_place: None,
        }
    }
}

/// The argument a selection gives a parameter.
#[ext(SelectingTerms)]
impl Selecting {
    /// Its arguments, as the call gives them.
    pub(crate) fn given(&self) -> &[Given] {
        &self.arguments
    }

    /// The written argument that fills this parameter before selection.
    pub(crate) fn argument_for(&self, signature: &Signature, slot: usize) -> Option<&Expr> {
        self.arguments
            .iter()
            .find(|given| given.key.public_parameter(signature) == Some(slot))
            .map(|given| &given.value)
    }
}

/// The names available before selection, across the operator and its candidates.
pub(super) struct OperatorOptions<'a> {
    /// Generic value parameters used as candidate selectors (GEN-6).
    pub(super) selecting: HashSet<&'a str>,
    /// Parameters that only the braces can supply (FN-18).
    pub(super) configuration: HashSet<&'a str>,
    /// Ordinary candidate-only options (GEN-6).
    ordinary: HashSet<&'a str>,
    /// The largest number of positional arguments any candidate can take,
    /// or no limit here because a signature has a positional pack.
    pub(super) positional_limit: Option<usize>,
}

impl OperatorOptions<'_> {
    /// An EXPR-10 brace entry first names a configuration parameter.
    /// Otherwise the existing generic and ordinary option binding applies.
    pub(super) fn name_key(&self, name: &str, brace: bool) -> Key {
        if brace && self.configuration.contains(name) {
            Key::Configuration(name.to_string())
        } else if self.selecting.contains(name) {
            Key::Generic(name.to_string())
        } else if brace {
            Key::Brace(name.to_string())
        } else {
            Key::Name(name.to_string())
        }
    }

    /// What an unknown name of a call of `operator` may be, written in its
    /// braces or not: a parameter that `public`, where it is given, declares,
    /// or an option. `written` are the names the call has.
    pub(super) fn near(
        &self,
        operator: &str,
        written: &HashSet<String>,
        public: Option<&Signature>,
        brace: bool,
    ) -> Among {
        let parameters = public.into_iter().flat_map(|public| &public.parameters);
        let names: HashSet<&str> = parameters
            .filter(|parameter| parameter.pack.is_none() && !parameter.configuration)
            .map(|parameter| parameter.name.as_str())
            .chain(self.selecting.iter().copied())
            .chain(self.ordinary.iter().copied())
            .chain(self.configuration.iter().copied().filter(|_| brace))
            .filter(|name| !written.contains(*name))
            .collect();
        let noun = if brace { "an option" } else { "a parameter" };
        among_names(format!("`{operator}`"), noun, names)
    }

    /// Whether the name belongs to an option in the argument's section.
    pub(super) fn accepts_name(&self, key: &Key) -> bool {
        key.name().is_some_and(|name| match key {
            Key::Configuration(_) | Key::Generic(_) => true,
            Key::Callback(_) => false,
            _ => self.ordinary.contains(name),
        })
    }
}

pub(super) fn options_of<'a>(
    public: &'a Signature,
    candidates: &[(usize, usize, &'a Signature)],
) -> OperatorOptions<'a> {
    let mut options = OperatorOptions {
        selecting: HashSet::new(),
        configuration: HashSet::new(),
        ordinary: HashSet::new(),
        positional_limit: Some(0),
    };
    for signature in
        std::iter::once(public).chain(candidates.iter().map(|(_, _, signature)| *signature))
    {
        options.selecting.extend(
            signature
                .generics
                .iter()
                .filter(|generic| matches!(generic.kind, GenericKind::Value(_)))
                .map(|generic| generic.name.as_str()),
        );
        options.configuration.extend(
            signature
                .parameters
                .iter()
                .filter(|parameter| parameter.configuration)
                .map(|parameter| parameter.name.as_str()),
        );
        options.positional_limit = options.positional_limit.and_then(|maximum| {
            (!signature
                .parameters
                .iter()
                .any(|parameter| parameter.pack == Some(Pack::Positional)))
            .then(|| maximum.max(signature.positional_parameters().count()))
        });
    }
    for &(_, _, signature) in candidates {
        let shared: HashSet<_> = public.candidate_parameters(signature).flatten().collect();
        options.ordinary.extend(
            signature
                .parameters
                .iter()
                .enumerate()
                .filter(|(index, parameter)| !parameter.configuration && !shared.contains(index))
                .map(|(_, option)| option.name.as_str()),
        );
    }
    options
}
