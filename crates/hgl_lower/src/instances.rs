//! The instances of generic declarations a target writes. Part of
//! lowering: a transpiler writes each before it writes the modules.
//!
//! The analyser's monomorphisation pass makes them, under the target's
//! limits, before lowering starts ([`hgl_analyser::monomorphise`]): which
//! declarations are written by instance, which instances a program asks
//! for, and with what each is specialised (GEN-2, GEN-16, FN-8, FN-17,
//! CEVAL-1, CRUN-8). Lowering reads each instance it made by its
//! position, and adds what a target needs to write it: a name of its
//! own ([`Instance::suffix`]), and the runtime slot of each argument.
//! A node or a graph is written with the types of its inputs, so
//!
//! ```text
//! fn identity_sum<T>(lhs: T, rhs: T) -> T
//!     requires add_(T, T) -> T => lhs +{invalid: .identity} rhs
//! ```
//!
//! called with two `f64` and with two `str` is two graphs, whose
//! [`Instance::suffix`]es are `f64` and `str`. The graph asks for
//! core's candidate of `+` for `f64`, which core's OPS-9 gives a body
//! of its own, written as an instance too. For tenor date movement the
//! instances call the selected calendar and rolling operations (TEN-5,
//! TEN-6, TEN-7, TEN-8).

use std::collections::{BTreeMap, HashMap, HashSet};

use hgl_analyser::hir::{Answer, Argument, Body, Callee, Expectations, ExprKind, PackKey};
use hgl_analyser::instance_set::TypeKey;
use hgl_analyser::monomorphise::{Chosen, Monomorphised};
use hgl_analyser::{
    Argument as GenericArgument, DeclarationKind, Detail, InstanceId, InstanceKey, Program, Role,
    Signature, Type,
};
use hgl_diagnostics::Location;

pub use hgl_analyser::monomorphise::{
    CallableLimit, CallableLimits, Wiring, core_function, run_result, run_wiring, trace_payload,
};

use crate::packs::{Captures, Slot, expanded};

/// A declaration specialized for one set of generic and function
/// arguments (GEN-2, FN-17).
pub struct Instance {
    /// The analyser's instance this one writes.
    pub id: InstanceId,
    /// Position in the lowering pass, whose order can differ from the analyser’s.
    pub(crate) position: usize,
    /// What the instance is: what tells one instance from another.
    key: InstanceKey,
    /// What follows the declaration's own name in the name a target
    /// gives the instance: the generic arguments, each character that is
    /// no letter or digit as `_`, and a number where two instances would
    /// otherwise have one name.
    pub suffix: String,
    /// Its signature, with the generic arguments in place.
    pub signature: Signature,
    /// Its body, with them in place, and each operation the declaration
    /// requires as the call of the candidate that answers it (GEN-16).
    pub body: Body,
    /// The declaration's `expect` lines, with the arguments in place as
    /// in [`Instance::body`] (FN-20): `None` for a declaration with none,
    /// and where they do not read in the instance, which the analyser
    /// reports and a target declines.
    pub expectations: Option<Expectations>,
    /// The original slot and key of each runtime parameter, when
    /// expanding its packs changed the parameter list.
    slots: Option<Vec<Slot>>,
    /// Where an expression still needs a pack as a whole.
    pub pack_use: Option<Location>,
    /// True when an `instantiate` declaration explicitly requested this
    /// instance as a standalone root (GEN-8).
    pub materialized: bool,
}

impl Instance {
    /// What the instance is ([`InstanceKey`]).
    pub fn key(&self) -> &InstanceKey {
        &self.key
    }

    /// Its position among all instances, by which
    /// [`Instances::at`] and a [`BodyId`](crate::services::BodyId) name it.
    pub fn position(&self) -> usize {
        self.position
    }

    /// The concrete parameter an analysed argument supplies.
    pub fn parameter(&self, argument: &Argument) -> Option<usize> {
        if matches!(argument.value.kind, ExprKind::StaticCallable(_)) {
            return None;
        }
        match &self.slots {
            Some(slots) => slots.iter().position(|slot| slot.takes(argument)),
            None => argument.parameter.filter(|_| argument.pack.is_none()),
        }
    }

    /// The concrete parameter that `slot` of the declaration became.
    pub(crate) fn slot(&self, slot: &Slot) -> Option<usize> {
        match &self.slots {
            Some(slots) => slots.iter().position(|own| own == slot),
            None => slot.is_fixed().then_some(slot.parameter),
        }
    }

    /// Maps a runtime parameter index back to the declaration's
    /// parameter, which owns its default (UNIT-8).
    pub fn original_parameter(&self, index: usize) -> usize {
        self.slots
            .as_ref()
            .map_or(index, |slots| slots[index].parameter)
    }
}

/// Runtime slots for a native value call with packed inputs (FN-8).
/// A native declaration has no HGL body to specialize.
pub struct NativePack {
    /// The concrete runtime parameters, with packed slots expanded.
    pub signature: Signature,
    slots: Vec<Slot>,
}

impl NativePack {
    /// Expand a native value candidate's fixed and packed parameters.
    pub fn of(program: &Program, callee: &Callee, arguments: &[Argument]) -> Option<Self> {
        let (module, declaration) = callee.declaration()?;
        let owner = &program.modules[module];
        if !matches!(
            owner.declarations[declaration].kind,
            DeclarationKind::NativeCandidate(Role::Value, _)
                | DeclarationKind::NativeFunction(Role::Value)
        ) {
            return None;
        }
        let Detail::Callable(signature) = &owner.details[declaration] else {
            return None;
        };
        if !signature
            .parameters
            .iter()
            .any(|parameter| parameter.pack.is_some())
        {
            return None;
        }

        let captures = Captures::of(program, callee, signature, arguments);
        let (signature, slots) = expanded(signature.clone(), captures);
        Some(Self {
            signature,
            slots: slots?,
        })
    }

    /// The concrete slot of the supplied argument.
    pub fn parameter(&self, argument: &Argument) -> Option<usize> {
        self.slots.iter().position(|slot| slot.takes(argument))
    }

    /// The declaration's slot owns a fixed input's default (UNIT-8),
    /// even when expanding an earlier pack moved its runtime position.
    pub fn original_parameter(&self, index: usize) -> usize {
        self.slots[index].parameter
    }
}

/// The suffixes that the instances of one declaration have so far.
#[derive(Default)]
pub(crate) struct Suffixes(HashSet<String>);

impl Suffixes {
    /// The suffix of the next instance, whose arguments read as `plain`. Two
    /// sets of arguments may differ only in characters that are no letter or
    /// digit: a number then tells them apart.
    pub(crate) fn add(&mut self, plain: &str) -> String {
        let mut suffix = plain.to_string();
        // How many instances there are before this one.
        let mut number = self.0.len();
        // `insert` is false where the set holds the suffix already.
        while !self.0.insert(suffix.clone()) {
            suffix = format!("{plain}_{number}");
            number += 1;
        }
        suffix
    }
}

/// One body of a declaration, with its generic arguments in place.
pub(crate) struct Concrete<'a> {
    /// The suffix of its instance (GEN-2), if it is one's.
    pub(crate) instance: Option<&'a str>,
    /// What it takes and gives.
    pub(crate) signature: &'a Signature,
    /// Its statements and locals.
    pub(crate) body: &'a Body,
    /// Its `expect` lines (FN-20). `None` also where an instance's do not
    /// read in it, which a target declines.
    pub(crate) expectations: Option<&'a Expectations>,
}

/// The instances a target writes, by declaration, in the order they
/// were first asked for.
#[derive(Default)]
pub struct Instances {
    /// By the declaration: the position of its module in the program,
    /// and its position among that module's declarations.
    declared: BTreeMap<(usize, usize), Vec<Instance>>,
    /// Where the pass's instance at each position is in `declared`.
    positions: Vec<((usize, usize), usize)>,
    /// What the pass made, for its lookups.
    made: Monomorphised,
    /// CTRL-5: graph bodies shared by selection and reference lowering.
    /// Graphs register their expansions through the shared instance table.
    pub(crate) expansions: std::cell::RefCell<crate::body::Expansions>,
}

impl Instances {
    /// The instances `program` asks for, as the monomorphisation pass
    /// made them for a target ([`hgl_analyser::monomorphise`]), each
    /// given a name of its own.
    pub fn of(program: &Program, mut made: Monomorphised) -> Instances {
        let mut instances = Instances::default();
        let mut suffixes: HashMap<(usize, usize), Suffixes> = HashMap::new();
        for (position, made) in made.take_instances().into_iter().enumerate() {
            let declaration = made.key.declaration;
            let found = instances.declared.entry(declaration).or_default();
            let plain = plain_name(program, &made.key, &made.requirements);
            let suffix = suffixes.entry(declaration).or_default().add(&plain);
            instances.positions.push((declaration, found.len()));
            found.push(Instance {
                id: made.id,
                position,
                key: made.key,
                suffix,
                signature: made.signature,
                body: made.body,
                expectations: made.expectations,
                slots: made.slots,
                pack_use: made.pack_use,
                materialized: made.materialized,
            });
        }
        instances.made = made;
        instances
    }

    /// The instance at the pass's position `index`.
    pub fn at(&self, index: usize) -> Option<&Instance> {
        let (declaration, position) = self.positions.get(index)?;
        self.declared.get(declaration)?.get(*position)
    }

    /// True for a declaration that is written by instance: a function or
    /// a candidate with generic parameters and a body.
    pub fn instanced(&self, program: &Program, module: usize, declaration: usize) -> bool {
        self.made.instanced(program, module, declaration)
    }

    /// A call in a test uses an instance of its body with the test candidates visible.
    pub fn instanced_call(&self, program: &Program, callee: &Callee) -> bool {
        self.made.instanced_call(program, callee)
    }

    /// OPS-14: what the program declares for the types that core's `compare_`
    /// of two values typed as the abstract struct `parent` reaches, with the
    /// candidates of `scope` in view ([`Monomorphised::part_orders`]).
    pub fn part_orders(
        &self,
        parent: &Type,
        scope: Option<hgl_analyser::TestCandidateScope>,
    ) -> &[hgl_analyser::PartOrder] {
        self.made.part_orders(parent, scope)
    }

    /// The bodies that a target writes of `declaration` of `module`: its own,
    /// or those of its instances where it is written by instance (GEN-2).
    /// None for a declaration with no body.
    pub(crate) fn concrete<'a>(
        &'a self,
        program: &'a Program,
        module: usize,
        declaration: usize,
    ) -> impl Iterator<Item = Concrete<'a>> {
        let unit = &program.modules[module];
        let own = match (unit.details.get(declaration), unit.bodies.get(declaration)) {
            (Some(Detail::Callable(signature)), Some(Some(body)))
                if !self.instanced(program, module, declaration) =>
            {
                Some(Concrete {
                    instance: None,
                    signature,
                    body,
                    expectations: unit.expectations.get(declaration),
                })
            }
            _ => None,
        };
        let made = self.declared(module, declaration).iter();
        own.into_iter().chain(made.map(|instance| Concrete {
            instance: Some(&instance.suffix),
            signature: &instance.signature,
            body: &instance.body,
            expectations: instance.expectations.as_ref(),
        }))
    }

    /// The instances of `declaration` of `module`, in the order they
    /// were first asked for.
    pub fn declared(&self, module: usize, declaration: usize) -> &[Instance] {
        self.declared
            .get(&(module, declaration))
            .map_or(&[], Vec::as_slice)
    }

    /// The instance of `declaration` of `module` for the generic
    /// arguments `generics`. `None` where they are not whole, or the
    /// declaration has no body to write.
    pub fn find(
        &self,
        program: &Program,
        declaration: (usize, usize),
        generics: &[GenericArgument],
    ) -> Option<&Instance> {
        self.at(self.made.find(program, declaration, generics)?)
    }

    /// GEN-8: the concrete definition selected for an explicit request.
    pub fn find_request(
        &self,
        program: &Program,
        request: &hgl_analyser::InstantiationRequest,
    ) -> Option<&Instance> {
        self.at(self.made.find_request(program, request)?)
            .filter(|instance| instance.materialized)
    }

    /// The concrete instance this analysed call requests, including any
    /// captured argument types and keys (FN-8, GEN-10).
    pub fn find_call(
        &self,
        program: &Program,
        callee: &Callee,
        arguments: &[Argument],
    ) -> Option<&Instance> {
        self.at(self.made.find_call(program, callee, arguments)?)
    }

    /// The position of [`Instances::find_call`]'s instance.
    pub(crate) fn position(
        &self,
        program: &Program,
        callee: &Callee,
        arguments: &[Argument],
    ) -> Option<usize> {
        self.made.find_call(program, callee, arguments)
    }

    /// What each table chooses from for this call of a dispatch or a mesh
    /// (GEN-39c, GEN-40).
    pub(crate) fn chosen(
        &self,
        program: &Program,
        callee: &Callee,
        arguments: &[Argument],
    ) -> Vec<Chosen> {
        self.made.chosen(program, callee, arguments)
    }

    /// The limits the analyser used for these instances (FN-17).
    pub fn callable_limits(&self) -> CallableLimits {
        self.made.callable_limits()
    }

    /// The reason this missing instance exceeded the target's limits.
    pub fn callable_limit(
        &self,
        program: &Program,
        callee: &Callee,
        arguments: &[Argument],
    ) -> Option<CallableLimit> {
        self.made.callable_limit(program, callee, arguments)
    }
}

/// Names a function argument with const text, which stays out of a target's name.
const CONST_FUNCTION_PREFIX: &str = "function with const inputs[";

/// An instance that uses a test's candidate has different evidence from
/// the same call with another test's candidate or with the module's (TST-1).
fn uses_test_candidate(program: &Program, answer: &Answer) -> bool {
    match answer {
        Answer::Candidate {
            module,
            declaration,
            requirements,
            ..
        } => {
            program.modules[*module].declarations[*declaration]
                .test_owner
                .is_some()
                || requirements
                    .iter()
                    .any(|answer| uses_test_candidate(program, answer))
        }
        _ => false,
    }
}

/// What follows the declaration's own name in the name a target gives
/// an instance: its generic arguments, its test scope, its packs'
/// entries, the functions it is given and, where a test's candidate
/// answers one, its requirements, each character that is no letter or
/// digit as `_`. A const input is marked, not written out.
fn plain_name(program: &Program, key: &InstanceKey, requirements: &[Answer]) -> String {
    let Some(Detail::Callable(signature)) = &program.modules[key.declaration.0]
        .details
        .get(key.declaration.1)
    else {
        return String::new();
    };
    let mut parts: Vec<String> = key
        .generics
        .iter()
        .filter_map(|argument| argument.text())
        .collect();
    if let Some(scope) = key.scope {
        parts.push(scope.text(program));
    }
    if signature
        .parameters
        .iter()
        .any(|parameter| parameter.pack.is_some())
    {
        parts.push("arguments".to_string());
        for (parameter, captured, ty) in key.pack_entries.iter().flatten() {
            let captured = match captured {
                PackKey::Position(index) => index.to_string(),
                PackKey::Name(name) => name.clone(),
            };
            // FN-17: a function given whole is named by what it is.
            let function = match ty {
                TypeKey::Function(_, function) => function.text(program),
                _ => None,
            };
            parts.push(match function {
                Some((_, true)) => format!("{CONST_FUNCTION_PREFIX}{parameter}[{captured}]]"),
                Some((target, false)) => format!("function[{parameter}[{captured}]]:{target}"),
                None => format!("{parameter}[{captured}]:{}", ty.whole().unwrap_or_default()),
            });
        }
    }
    for (slot, parameter) in signature.parameters.iter().enumerate() {
        if !matches!(parameter.ty, Type::Function(_)) {
            continue;
        }
        let Some((target, has_const)) = key
            .functions
            .iter()
            .find(|(given, _)| *given == slot)
            .and_then(|(_, target)| target.text(program))
        else {
            continue;
        };
        // A const input's text stays out of the name.
        if has_const {
            parts.push(format!("{CONST_FUNCTION_PREFIX}{slot}]"));
        } else {
            parts.push(format!("function[{slot}]:{target}"));
        }
    }
    if requirements
        .iter()
        .any(|answer| uses_test_candidate(program, answer))
    {
        parts.push("test requirements".to_string());
        parts.extend(key.answers.iter().filter_map(|answer| answer.text(program)));
    }
    let mut plain: String = parts
        .join("_")
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() {
                character
            } else {
                '_'
            }
        })
        .collect();
    if !key.constants.is_empty() {
        // The suffix distinguishes const instances without embedding
        // the text of a potentially long pattern in an identifier.
        plain.push_str("_const");
    }
    plain
}
