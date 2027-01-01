//! What the modules' own tests need of a program (UNIT-14, TST-1).
//!
//! ```text
//! typed tests --[Needed::of]--> declarations they evaluate, defaults nothing leaves out
//! ```
//!
//! A module can leave an operator for each application to implement. Without
//! an application, a declaration that calls it is in error. Only a test that
//! evaluates the declaration is in error with it.
//!
//! The names a test reaches say too much. A symbol selects one candidate of
//! its operator (GEN-5), and a call evaluates a default only where it leaves
//! the argument out (UNIT-8). So this follows the parts of [`super`] from the
//! typed tests, and the instances that the calls make, where a generic body
//! has its calls selected (GEN-7).

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use hgl_diagnostics::Location;

use super::callbacks::{CallbackUses, supplied_slots};
use super::{Declared, PackBodies, Part, parts_of, reads_of};
use crate::TestCandidateScope;
use crate::body::{OwnerId, Slot, Use};
use crate::call_inputs::{LeftOut, left_out};
use crate::constant_terms::bare_struct_generic_defaults;
use crate::expected_calls::instance_of;
use crate::hir::{Answer, Argument, Body, Callee, Expr, ExprKind};
use crate::instance_set::{
    Instance, InstanceKey, TypeKey, visit_anonymous_bodies, walk_nested_calls,
};
use crate::program::{Binding, DeclarationKind, Program};
use crate::types::Detail;
use crate::values::part_equalities::{PartEqualities, compared_by_parts};
use crate::values::{BranchTables, HeaderConstants};

/// What evaluating the tests of a program's modules reads.
#[derive(Default)]
pub(crate) struct Needed {
    /// The declarations it reads.
    owners: HashSet<OwnerId>,
    /// Where each default of those is written that no call leaves to it.
    unread_defaults: Vec<Location>,
}

impl Needed {
    /// What the tests of the modules of `program` need. `headers` are its
    /// generic defaults and enum numbers.
    pub(crate) fn of(program: &Program, headers: &HeaderConstants) -> Self {
        // Only the answer is kept: the program has its instances already.
        let _apart = program.read_apart();
        let callbacks = CallbackUses::of(program);
        let mut walk = Walk::new(program, headers, &callbacks);
        walk.start();
        walk.finish();
        let owner =
            |&(module, position): &Declared| program.modules[module].declarations[position].owner;
        Self {
            owners: walk.declared.iter().filter_map(owner).collect(),
            unread_defaults: (walk.declared.iter())
                .flat_map(|&declared| walk.unread_defaults(declared))
                .collect(),
        }
    }

    /// Whether the tests need the declaration `owner`.
    pub(crate) fn has(&self, owner: OwnerId) -> bool {
        self.owners.contains(&owner)
    }

    /// Whether `at` is in a default that the tests give no call.
    pub(crate) fn in_unread_default(&self, at: Location) -> bool {
        self.unread_defaults.iter().any(|default| {
            default.file == at.file
                && default.span.start <= at.span.start
                && at.span.end <= default.span.end
        })
    }
}

/// Follows what the tests evaluate.
struct Walk<'a> {
    program: &'a Program,
    headers: &'a HeaderConstants,
    callbacks: &'a CallbackUses,
    packs: PackBodies,
    /// What each part reads where it is declared.
    parts: HashMap<Part, Vec<Part>>,
    /// The types, adaptors and interfaces that each declaration names.
    named: HashMap<OwnerId, Vec<Declared>>,
    /// The parts read, and those not followed yet.
    read: HashSet<Part>,
    waiting: Vec<Part>,
    /// The declarations that the parts read are of.
    declared: HashSet<Declared>,
    /// The instances made, and those not followed yet.
    made: HashSet<InstanceKey>,
    instances: Vec<Arc<Instance>>,
    /// The defaults that calls leave out, by place and as a call takes them,
    /// and those not followed yet.
    given: HashSet<(Location, String)>,
    defaults: Vec<Body>,
    /// The types compared part by part (OPS-2).
    compared: HashSet<(TypeKey, Option<TestCandidateScope>)>,
    /// The functions called where they are written (FN-7).
    direct: HashSet<Location>,
}

impl<'a> Walk<'a> {
    fn new(
        program: &'a Program,
        headers: &'a HeaderConstants,
        callbacks: &'a CallbackUses,
    ) -> Self {
        let mut packs = PackBodies::default();
        let mut gathered = Vec::new();
        for index in 0..program.modules.len() {
            parts_of(
                program,
                headers,
                index,
                callbacks,
                &mut packs,
                &mut gathered,
            );
        }
        let mut parts = HashMap::<Part, Vec<Part>>::new();
        for (part, reads) in gathered {
            parts.entry(part).or_default().extend(reads);
        }
        let mut named = HashMap::<OwnerId, Vec<Declared>>::new();
        for (owner, _, declared) in names(program) {
            if is_named_alone(kind(program, declared)) {
                named.entry(owner).or_default().push(declared);
            }
        }
        Self {
            program,
            headers,
            callbacks,
            packs,
            parts,
            named,
            read: HashSet::new(),
            waiting: Vec::new(),
            declared: HashSet::new(),
            made: HashSet::new(),
            instances: Vec::new(),
            given: HashSet::new(),
            defaults: Vec::new(),
            compared: HashSet::new(),
            direct: HashSet::new(),
        }
    }

    /// Reads the tests themselves: their blocks, their `bind`s and all that
    /// is declared for testing alone.
    fn start(&mut self) {
        let program = self.program;
        let mut tests = HashSet::new();
        for (index, module) in program.modules.iter().enumerate() {
            if module.application || Some(index) == program.core() {
                continue;
            }
            tests.extend(module.tests.iter().map(|test| test.owner));
            for body in module.test_bodies.iter().flatten() {
                self.body(body);
            }
            for (bind, body) in module.binds.iter().zip(&module.bind_bodies) {
                if bind.test.is_some() {
                    tests.insert(bind.owner);
                    body.iter().for_each(|body| self.body(body));
                }
            }
            for (position, declaration) in module.declarations.iter().enumerate() {
                if declaration.test_only {
                    self.declare((index, position));
                }
            }
        }
        let of_tests = |part: &&Part| {
            let (module, position) = part.declaration();
            program.modules[module].declarations[position].test_only
        };
        self.waiting.extend(self.parts.keys().filter(of_tests));
        // A size and a generic argument are values in the typed test.
        for (owner, in_skipped_branch, declared) in names(program) {
            if !tests.contains(&owner) || in_skipped_branch {
                continue;
            }
            match kind(program, declared) {
                DeclarationKind::Constant => self.waiting.push(Part::Constant(declared)),
                DeclarationKind::Struct
                    if bare_struct_generic_defaults(program, declared.0, declared.1).is_some() =>
                {
                    self.waiting.push(Part::StructDefaults(declared));
                }
                _ => {}
            }
        }
        for owner in tests {
            self.names_of(owner);
        }
    }

    /// Follows all that is read and not followed yet.
    fn finish(&mut self) {
        loop {
            if let Some(part) = self.waiting.pop() {
                self.part(part);
            } else if let Some(default) = self.defaults.pop() {
                self.body(&default);
            } else if let Some(instance) = self.instances.pop() {
                self.body(instance.body());
                if let Some(lines) = instance.expectations() {
                    self.body(&lines.as_body());
                }
            } else {
                return;
            }
        }
    }

    fn part(&mut self, part: Part) {
        if !self.read.insert(part) {
            return;
        }
        let declared = part.declaration();
        self.declare(declared);
        let reads = match part {
            Part::BoundBody(_, index) => self.packs.bound[&declared].get(index),
            Part::BoundDefault(_, slot, index) => {
                self.waiting.push(Part::Default(declared, slot));
                self.packs.bound_defaults.get(index).map(|(_, reads)| reads)
            }
            _ => self.parts.get(&part),
        };
        self.waiting.extend(reads.into_iter().flatten());

        let (program, headers) = (self.program, self.headers);
        let unit = &program.modules[declared.0];
        let default = |slot: usize| unit.defaults.get(declared.1)?.get(slot)?.as_ref();
        match part {
            Part::Body(_) => {
                if let Some(Some(body)) = unit.bodies.get(declared.1) {
                    self.body(body);
                }
                if let Some(lines) = unit.expectations.get(declared.1) {
                    self.body(&lines.as_body());
                }
            }
            Part::Constant(_) => {
                if let Some(Some(value)) = unit.constants.get(declared.1) {
                    self.value(&value.value);
                }
            }
            Part::Default(_, slot) | Part::FieldDefault(_, slot) => {
                if let Some(default) = default(slot) {
                    self.value(&default.value);
                }
            }
            Part::GenericDefault(_, slot) | Part::Number(_, slot) => {
                if let Some(value) = headers.get(&(declared, slot)) {
                    self.value(value);
                }
            }
            _ => {}
        }
    }

    /// Notes that something of `declared` is read, and with it what its
    /// header names.
    fn declare(&mut self, declared: Declared) {
        if !self.declared.insert(declared) {
            return;
        }
        let program = self.program;
        let unit = &program.modules[declared.0];
        let declaration = &unit.declarations[declared.1];
        if let Some(owner) = declaration.owner {
            self.names_of(owner);
        }
        if let Some((_, Some(operator))) = declaration.kind.candidate() {
            self.declare((operator.module, operator.declaration));
        }
        // GEN-39d, GEN-40: the program chooses among all of them as it runs.
        if declaration.kind.chooses_per_program() {
            for (module, unit) in program.modules.iter().enumerate() {
                let candidates = unit.declarations.iter().enumerate().filter(|(_, other)| {
                    matches!(other.kind.candidate(), Some((_, Some(operator)))
                        if (operator.module, operator.declaration) == declared)
                });
                self.waiting
                    .extend(candidates.map(|(position, _)| Part::Body((module, position))));
            }
        }
        // NATIVE-2: a part completes the declaration of its name.
        for (position, other) in unit.declarations.iter().enumerate() {
            if completes(other.kind, declaration.kind) && other.name == declaration.name {
                self.waiting.push(Part::Body((declared.0, position)));
            }
        }
    }

    /// Reads the types, adaptors and interfaces that `owner` names.
    fn names_of(&mut self, owner: OwnerId) {
        let named = self.named.get(&owner).into_iter().flatten();
        self.waiting
            .extend(named.flat_map(|&declared| [Part::Struct(declared), Part::Body(declared)]));
    }

    fn body(&mut self, body: &Body) {
        walk_nested_calls(&body.statements, &mut |value| self.expression(value));
    }

    fn value(&mut self, value: &Expr) {
        value.walk(&mut |part| {
            visit_anonymous_bodies(part, &mut |value| self.expression(value));
        });
    }

    /// Reads what evaluating `value` itself reads.
    fn expression(&mut self, value: &Expr) {
        let program = self.program;
        reads_of(
            program,
            value,
            self.callbacks,
            &mut self.packs,
            &mut self.waiting,
        );
        match &value.kind {
            ExprKind::Call {
                callee, arguments, ..
            } => {
                self.called(value, callee);
                self.omitted(callee, arguments);
                if callee.declaration().is_none() && self.direct.insert(value.at) {
                    let callbacks = self.callbacks;
                    for statements in callbacks.direct_bodies(program, value.at) {
                        walk_nested_calls(statements, &mut |value| self.expression(value));
                    }
                }
            }
            ExprKind::StaticCallable(callee) => self.called(value, callee),
            _ => {}
        }
        // OPS-2: `==` of two structs selects a candidate for each part.
        if let Some((ty, scope)) = compared_by_parts(program, value)
            && !crate::type_facts::mentions_any(&ty)
            && self.compared.insert((TypeKey::of(program, &ty), scope))
        {
            for call in program.part_calls(&ty, scope, value.at) {
                self.expression(&call);
            }
        }
    }

    /// Reads the function that `value`, a call or a function given, selects.
    fn called(&mut self, value: &Expr, callee: &Callee) {
        let Some(declared) = callee.declaration() else {
            return;
        };
        self.waiting.push(Part::Body(declared));
        self.answers(callee.requirements());
        // GEN-13: what is past the limit is reported where it is called.
        if self.made.len() < crate::INSTANCES
            && let Some((key, instance)) = instance_of(self.program, value)
            && self.made.insert(key)
        {
            self.instances.push(instance);
        }
    }

    /// GEN-16: the candidates that answer what a function requires.
    fn answers(&mut self, answers: &[Answer]) {
        for answer in answers {
            if let Answer::Candidate {
                module,
                declaration,
                requirements,
                ..
            } = answer
            {
                self.waiting.push(Part::Body((*module, *declaration)));
                self.answers(requirements);
            }
        }
    }

    /// UNIT-8: the defaults of the parameters that a call of `callee` leaves
    /// out, as written and as this call takes them.
    fn omitted(&mut self, callee: &Callee, arguments: &[Argument]) {
        let program = self.program;
        let Some(declared) = callee.declaration() else {
            return;
        };
        let unit = &program.modules[declared.0];
        let Some(Detail::Callable(signature)) = unit.details.get(declared.1) else {
            return;
        };
        let supplied = supplied_slots(arguments);
        for (slot, parameter) in signature.parameters.iter().enumerate() {
            if parameter.pack.is_some() || supplied.contains(&slot) {
                continue;
            }
            // One that is in error can have no typed expression.
            self.waiting.extend(self.default_of(callee, declared, slot));
            if let Some(LeftOut::Default(default)) = left_out(program, callee, slot, parameter)
                && self
                    .given
                    .insert((default.at, format!("{:?}", default.kind)))
            {
                self.defaults.push(default.body());
            }
        }
    }

    /// GEN-6g: the default that parameter `slot` of `callee` is written with,
    /// or else its operator's.
    fn default_of(&self, callee: &Callee, declared: Declared, slot: usize) -> Option<Part> {
        let program = self.program;
        let own = Part::Default(declared, slot);
        if (defaults_of(program, declared)).any(|(part, _)| part == own) {
            return Some(own);
        }
        let Callee::Candidate { operator, .. } = callee else {
            return None;
        };
        let signature =
            |(module, position): Declared| match program.modules[module].details.get(position) {
                Some(Detail::Callable(signature)) => Some(signature),
                _ => None,
            };
        signature(*operator)?
            .candidate_parameters(signature(declared)?)
            .position(|given| given == Some(slot))
            .map(|slot| Part::Default(*operator, slot))
    }

    /// Where each default of `declared` is written that nothing read. All of
    /// what is declared for testing alone is the tests' own.
    fn unread_defaults(&self, declared: Declared) -> Vec<Location> {
        let program = self.program;
        let declaration = &program.modules[declared.0].declarations[declared.1];
        let Some(owner) = declaration.owner.filter(|_| !declaration.test_only) else {
            return Vec::new();
        };
        let store = &program.body_tree;
        let body = store.owner(owner);
        let file = store.files[body.key.file as usize].file;
        (defaults_of(program, declared))
            .filter(|(part, _)| !self.read.contains(part))
            .map(|(_, root)| Location::new(file, body.origin(root.at).span))
            .collect()
    }
}

/// Each default that `declared` is written with, and its expression.
fn defaults_of(program: &Program, declared: Declared) -> impl Iterator<Item = (Part, Use)> + '_ {
    let owner = program.modules[declared.0].declarations[declared.1].owner;
    let is_struct = kind(program, declared) == DeclarationKind::Struct;
    let body = owner.map(|owner| program.body_tree.owner(owner));
    body.into_iter().flat_map(move |body| {
        let written = &body.declaration;
        body.roots.iter().filter_map(move |&(slot, root)| {
            let part = match slot {
                Slot::ConfigDefault(n) => Part::Default(declared, n as usize),
                Slot::ParamDefault(n) => {
                    Part::Default(declared, written.configuration.len() + n as usize)
                }
                Slot::GenericDefault(n) => Part::GenericDefault(declared, n as usize),
                // TYPE-4: only a named field has a position.
                Slot::MemberValue(n) if is_struct => {
                    let before = &written.members[..n as usize];
                    let position = before.iter().filter(|one| one.name.is_some()).count();
                    Part::FieldDefault(declared, position)
                }
                _ => return None,
            };
            Some((part, root))
        })
    })
}

fn kind(program: &Program, (module, position): Declared) -> DeclarationKind {
    program.modules[module].declarations[position].kind
}

/// Each declaration that a name of a module is bound to: the owner that names
/// it, and whether that is in a branch no type selects (CTRL-16).
fn names(program: &Program) -> impl Iterator<Item = (OwnerId, bool, Declared)> + '_ {
    let core = program.core();
    let modules =
        (program.modules.iter().enumerate()).filter(move |(index, _)| Some(*index) != core);
    modules
        .flat_map(|(_, module)| module.resolved_names())
        .flat_map(move |(owner, term, used)| {
            let skipped = term.is_some_and(|term| {
                program.in_skipped_branch(crate::body::TermKey::new(owner, term))
            });
            let (at, found) = match &used.binding {
                Binding::Declarations {
                    module,
                    declarations,
                } => (*module, declarations.as_slice()),
                _ => (0, &[][..]),
            };
            (found.iter()).map(move |&declaration| (owner, skipped, (at, declaration)))
        })
}

/// Whether a declaration of `kind` is read where it is named. A call says
/// which function or candidate it selects, and a constant is a part.
fn is_named_alone(kind: DeclarationKind) -> bool {
    matches!(
        kind,
        DeclarationKind::Struct
            | DeclarationKind::Enum
            | DeclarationKind::NativeType
            | DeclarationKind::Interface(_)
            | DeclarationKind::Adaptor
            | DeclarationKind::NativeAdaptor
    )
}

/// NATIVE-2, SVC-30: whether `part` is the kind of an implementation part of a
/// declaration of `kind`.
fn completes(part: DeclarationKind, kind: DeclarationKind) -> bool {
    match (part, kind) {
        (DeclarationKind::NativeImplementation(part), DeclarationKind::NativeFunction(role))
        | (
            DeclarationKind::NativeCandidateImplementation(part),
            DeclarationKind::NativeCandidate(role, _),
        ) => part == role,
        (DeclarationKind::NativeAdaptorImplementation, DeclarationKind::NativeAdaptor) => true,
        _ => false,
    }
}
