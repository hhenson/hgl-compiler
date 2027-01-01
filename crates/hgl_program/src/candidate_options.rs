//! The names a call of an operator can use beside the operator's own
//! parameters: the options its candidates declare (GEN-6).
//!
//! The analyser binds a call's arguments with it. [`crate::near_names`] asks
//! it what an unknown argument may have been. A function is an operator with
//! no candidates here: its options are its own.

use std::collections::HashSet;

use crate::program::{OperatorRef, Program};
use crate::program_tables::Key;
use crate::test_candidates::{TestCandidateScope, operator_candidates};
use crate::types::{Detail, GenericKind, Pack, Signature};

/// The names available before selection, across the operator and its candidates.
pub struct OperatorOptions<'a> {
    /// Generic value parameters used as candidate selectors (GEN-6).
    pub selecting: HashSet<&'a str>,
    /// Parameters that only the braces can supply (FN-18).
    pub configuration: HashSet<&'a str>,
    /// Ordinary candidate-only options (GEN-6).
    pub ordinary: HashSet<&'a str>,
    /// The largest number of positional arguments any candidate can take,
    /// or no limit here because a signature has a positional pack.
    pub positional_limit: Option<usize>,
}

impl OperatorOptions<'_> {
    /// An EXPR-10 brace entry first names a configuration parameter.
    /// Otherwise the existing generic and ordinary option binding applies.
    pub fn name_key(&self, name: &str, brace: bool) -> Key {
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

    /// Whether the name belongs to an option in the argument's section.
    pub fn accepts_name(&self, key: &Key) -> bool {
        match key {
            Key::Configuration(_) | Key::Generic(_) => true,
            Key::Name(name) | Key::Brace(name) => self.ordinary.contains(name.as_str()),
            Key::Callback(_) | Key::Position(_) | Key::ForwardedPosition(_) => false,
        }
    }
}

/// Every candidate of `operator`, a value or a temporal one, that the view
/// `scope` has (TST-1, UNIT-14), with its module and declaration.
pub fn visible_candidates(
    program: &Program,
    scope: Option<TestCandidateScope>,
    operator: OperatorRef,
) -> Vec<(usize, usize, &Signature)> {
    operator_candidates(program, operator, true)
        .filter(|&(module, _, one)| TestCandidateScope::sees(program, scope, module, one))
        .filter_map(
            |(module, index, _)| match program.modules[module].details.get(index) {
                Some(Detail::Callable(signature)) => Some((module, index, signature)),
                _ => None,
            },
        )
        .collect()
}

/// The options of the operator `public` with these candidates, each with its
/// module and declaration.
pub fn options_of<'a>(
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
