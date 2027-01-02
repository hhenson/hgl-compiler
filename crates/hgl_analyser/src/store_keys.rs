//! The keys of the global store across a whole program: one type for
//! each (TIME-12, core's CAP-6). A pass of the analyser, run once every
//! body of the program is typed: it reads the typed bodies and nothing
//! else.
//!
//! TIME-12: "All uses of a key bind the same exact ordinary type: a use
//! of another type rejects where the two uses are in one program, and
//! fails as it runs where they are not, each with `store.key_type`." The
//! catalogue says what a use is, and where the report goes: "a `put` or
//! a `get` of another type than an earlier use of the key has (TIME-12,
//! core's CAP-6); the later use".
//!
//! UNIT-14: each application is a program of its own, made of the modules and
//! that application. So the uses of two applications are not compared with each
//! other, and those of the modules are compared with each application's.

use crate::const_inputs::StoreRouteReads;
use crate::known_constants::KnownBindings;
use crate::values::DeclarationOperands;
use crate::values::SelectingTerms;
use easy_ext::ext;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use hgl_diagnostics::{Category, Diagnostics, Location};
use hgl_source::FileId;

use crate::body::OwnerId;
use crate::declared::substitute_within;
use crate::hir::{Argument as CallArgument, Body, Callee, Expr, ExprKind};
use crate::instance_set::{
    CheckedInstance, visit_anonymous_bodies, walk_body_calls, walk_nested_calls,
};
use crate::program::Program;
use crate::type_facts::{mentions_any, type_has_instance_query};
use crate::types::{Argument, Detail, Type};
use crate::values::{MakingCall, emit_labeled_instance_report, walk_declared_calls};
use crate::{codes, error};

/// One use of a key: the key, the type the use binds it to, and where
/// the use is written.
struct KeyUse {
    key: String,
    ty: Type,
    at: Location,
    /// For a use of an instance, the calls that make the instance, from
    /// the innermost out (GEN-7p). Empty for one read where it is declared.
    made_by: Vec<MakingCall>,
}

/// Store uses made concrete while reading a callable instance.
#[derive(Default)]
pub(crate) struct KeyUses {
    key_uses: Vec<KeyUse>,
    /// FN-7: reuse the module's call-site index across its instances.
    direct: HashMap<usize, HashMap<Location, Vec<usize>>>,
}

impl KeyUses {
    /// The uses in an instance of `callee`, in its body and in its
    /// `expect` lines (FN-20). They are read from the instance where it is
    /// checked. Otherwise, where `declared_uses` asks for it, those with a
    /// payload of a generic type are read from the declaration, with what the
    /// instance gives its generic parameters. `paths` tells the calls that
    /// make the instance, a path for each call outside every instance that
    /// leads to it. Returns whether the instance has any key uses.
    pub(crate) fn in_instance(
        &mut self,
        program: &Program,
        callee: (usize, usize),
        (checked, declared_uses): (Option<&CheckedInstance>, bool),
        given: &[(Location, &Argument)],
        paths: &dyn Fn() -> Vec<Vec<MakingCall>>,
    ) -> bool {
        let mut found = Vec::new();
        match checked {
            Some(instance) => instance.walk_calls_with_lines(&mut |expression| {
                found.extend(key_use(program, None, expression, &[]));
            }),
            None if declared_uses && program.generic_payload_bodies.contains(&callee) => {
                walk_declared_calls(&program.modules[callee.0], callee.1, &mut |expression| {
                    found.extend(key_use(program, None, expression, given));
                });
            }
            None => {}
        }
        // TIME-12, CAP-6: a direct anonymous body keeps the declaration's
        // types even when the enclosing body has been read again (GEN-7).
        let module = &program.modules[callee.0];
        if (checked.is_some() || declared_uses)
            && program.generic_payload_bodies.contains(&callee)
            && !module.direct_anonymous.is_empty()
        {
            let source = match checked {
                Some(instance) => Some((&instance.body, instance.expectations.as_ref())),
                None => module.bodies[callee.1]
                    .as_ref()
                    .map(|body| (body, module.expectations.get(callee.1))),
            };
            if let Some((body, lines)) = source {
                let index = self
                    .direct
                    .entry(callee.0)
                    .or_insert_with(|| crate::values::direct_index(module));
                crate::values::walk_direct_calls(module, index, body, lines, &mut |expression| {
                    found.extend(key_use(program, None, expression, given));
                });
            }
        }
        if found.is_empty() {
            return false;
        }
        for made_by in paths() {
            self.key_uses.extend(found.iter().map(|used| KeyUse {
                key: used.key.clone(),
                ty: used.ty.clone(),
                at: used.at,
                made_by: made_by.clone(),
            }));
        }
        true
    }
}

/// The types each known store key is used with, as text that no other type is
/// written as (TIME-12): by the key, and by the path of the application whose
/// use it is, `None` for one of the modules (UNIT-14).
pub(crate) type KeyTypes = BTreeMap<String, BTreeMap<Option<String>, BTreeSet<String>>>;

/// Whether each key of `case` has the types that `known` gives it, in every
/// program that has a use of both (TIME-12, UNIT-14).
pub(crate) fn same_types(known: &KeyTypes, case: &KeyTypes) -> bool {
    case.iter().all(|(key, uses)| {
        let Some(before) = known.get(key) else {
            return true;
        };
        uses.iter().all(|(application, types)| {
            before.iter().all(|(other, known)| {
                let apart = application.is_some() && other.is_some() && application != other;
                apart || known == types
            })
        })
    })
}

/// The applications of a program, by their files (UNIT-14).
struct Applications(HashMap<FileId, usize>);

impl Applications {
    fn of(program: &Program) -> Self {
        let modules = program.modules.iter().enumerate();
        let files = modules
            .filter(|(_, module)| module.application)
            .flat_map(|(index, module)| module.files.iter().map(move |file| (file.file, index)));
        Self(files.collect())
    }

    /// How many applications the program has.
    fn count(&self) -> usize {
        self.0.values().collect::<HashSet<_>>().len()
    }

    /// The application that a use is of: the one it is written in, or the one
    /// with a call that makes its instance. `None` for a use of the modules,
    /// which every application has.
    fn of_use(&self, used: &KeyUse) -> Option<usize> {
        let calls = used.made_by.iter().map(MakingCall::at);
        std::iter::once(used.at)
            .chain(calls)
            .find_map(|at| self.0.get(&at.file).copied())
    }
}

/// The first use of one key, of the modules and of each application.
#[derive(Default)]
struct FirstUses {
    shared: Option<usize>,
    own: BTreeMap<usize, usize>,
}

impl FirstUses {
    /// Records the use at `index`, of `application`, where it is the first.
    fn add(&mut self, application: Option<usize>, index: usize) {
        match application {
            Some(application) => {
                self.own.entry(application).or_insert(index);
            }
            None => {
                self.shared.get_or_insert(index);
            }
        }
    }

    /// The first use in each program that has the uses of `application`, or
    /// those of the modules where `None`, of `applications` in all.
    fn in_programs(&self, application: Option<usize>, applications: usize) -> Vec<usize> {
        let with = |own: Option<usize>| self.shared.into_iter().chain(own).min();
        match application {
            Some(application) => with(self.own.get(&application).copied())
                .into_iter()
                .collect(),
            None => {
                // An application with no use of its own has the modules' alone.
                let plain = applications == 0 || self.own.len() < applications;
                let plain = plain.then(|| with(None)).flatten();
                let own = self.own.values().filter_map(|&own| with(Some(own)));
                own.chain(plain).collect()
            }
        }
    }
}

/// A use of a key, told without the program it was read in.
struct SeenUse {
    key: String,
    /// The type, as [`KeyTypes`] writes it and as a report does.
    ty: String,
    shown: String,
    at: Location,
    /// The calls out to the one rejected ([`rejected_path`]).
    path: Vec<MakingCall>,
}

impl SeenUse {
    fn of(program: &Program, used: &KeyUse) -> Self {
        let shown = used.ty.to_string();
        Self {
            key: used.key.clone(),
            ty: crate::canonical::canonical(program, &used.ty).unwrap_or_else(|| shown.clone()),
            shown,
            at: used.at,
            path: rejected_path(program, used).to_vec(),
        }
    }

    /// The place that a report of the use is at.
    fn rejected_at(&self) -> Location {
        self.path.last().map_or(self.at, MakingCall::at)
    }

    /// Reports the use, whose key has another type at `earlier`.
    fn reject(&self, earlier: &Self, diagnostics: &mut Diagnostics) {
        let report = error(
            Category::Injectable,
            codes::STORE_KEY_TYPE,
            self.at,
            format!(
                "{} is used here as `{}`, and before as `{}`: a key has one type in a program",
                named(&self.key),
                self.shown,
                earlier.shown
            ),
            "TIME-12",
        )
        .with_related(earlier.at, "used here before");
        if self.path.is_empty() {
            diagnostics.emit(report);
        } else {
            let source = "the instance uses the key here";
            emit_labeled_instance_report(report, &[self.path.as_slice()], diagnostics, source);
        }
    }
}

/// A key, as a report starts with it.
fn named(key: &str) -> String {
    format!("the key `\"{key}\"` of the global store")
}

/// A place in the files of a program, in its order.
type Position = (Option<(usize, usize)>, u32);

/// The place of a location in the files of `program`.
fn positions(program: &Program) -> impl Fn(Location) -> Position + use<> {
    let mut order = HashMap::new();
    for (module_index, module) in program.modules.iter().enumerate() {
        for (file_index, file) in module.files.iter().enumerate() {
            order.insert(file.file, (module_index, file_index));
        }
    }
    move |at| (order.get(&at.file).copied(), at.span.start)
}

/// What sorts uses in the order written, and those of one place in the order
/// of the calls that make their instances, from the outermost in.
fn written_order(
    position: &impl Fn(Location) -> Position,
    at: Location,
    made_by: impl Iterator<Item = Location>,
) -> (Position, Vec<Position>) {
    (position(at), made_by.map(position).collect())
}

/// Compare the known keys and exact types of native get and put calls (TIME-12).
/// Uses in the original bodies and concrete instances are compared together.
/// Gives the types of each key.
pub(crate) fn key_types(
    program: &Program,
    KeyUses {
        key_uses: instances,
        ..
    }: KeyUses,
    diagnostics: &mut Diagnostics,
) -> KeyTypes {
    let mut key_uses = Vec::new();
    for module in &program.modules {
        let bodies = module
            .declarations
            .iter()
            .zip(&module.bodies)
            .filter_map(|(declaration, body)| body.as_ref().map(|body| (declaration.owner, body)))
            .chain(
                module
                    .tests
                    .iter()
                    .zip(&module.test_bodies)
                    .filter_map(|(test, body)| body.as_ref().map(|body| (Some(test.owner), body))),
            )
            .chain(module.store_body.as_ref().map(|body| (None, body)))
            .chain(
                module
                    .binds
                    .iter()
                    .zip(&module.bind_bodies)
                    .filter_map(|(bind, body)| body.as_ref().map(|body| (Some(bind.owner), body))),
            );
        // TIME-12 includes anonymous bodies in both statements and entry arguments.
        let mut read = |owner: Option<OwnerId>, body: &Body| {
            walk_body_calls(body, &mut |expression| {
                key_uses.extend(key_use(program, owner, expression, &[]));
            });
        };
        for (owner, body) in bodies {
            read(owner, body);
        }
        // FN-20: a condition uses a key as the body does.
        for (declaration, lines) in module.declarations.iter().zip(&module.expectations) {
            if !lines.lines.is_empty() {
                read(declaration.owner, &lines.as_body());
            }
        }
        // FN-7: a call of an anonymous function on the spot has no callee to
        // hold the body, which is kept beside the module's own.
        for direct in &module.direct_anonymous {
            walk_nested_calls(&direct.statements, &mut |expression| {
                key_uses.extend(key_use(program, None, expression, &[]));
            });
        }
        if let Some(run) = &module.run_body {
            run.call.walk(&mut |value| {
                visit_anonymous_bodies(value, &mut |expression| {
                    key_uses.extend(key_use(program, None, expression, &[]));
                });
            });
        }
    }
    let position = positions(program);
    key_uses.extend(instances);
    key_uses.sort_by_cached_key(|used| {
        let made_by = used.made_by.iter().rev().map(MakingCall::at);
        written_order(&position, used.at, made_by)
    });
    let seen: Vec<_> = (key_uses.iter())
        .map(|used| SeenUse::of(program, used))
        .collect();
    let mut types = KeyTypes::new();
    let applications = Applications::of(program);
    let count = applications.count();
    let owners: Vec<_> = (key_uses.iter())
        .map(|used| applications.of_use(used))
        .collect();
    for (used, owner) in seen.iter().zip(&owners) {
        let path = owner.map(|index| program.modules[index].path.clone());
        let known = types.entry(used.key.clone()).or_default();
        known.entry(path).or_default().insert(used.ty.clone());
    }
    // The uses that gave each key its type so far, one in each program.
    let mut first: HashMap<&str, FirstUses> = HashMap::new();
    let mut reported = HashSet::new();
    // The uses rejected where they are declared, which no instance repeats.
    let mut declared: Vec<&KeyUse> = Vec::new();
    for (index, found) in key_uses.iter().enumerate() {
        let uses = first.entry(found.key.as_str()).or_default();
        uses.add(owners[index], index);
        let earlier = (uses.in_programs(owners[index], count).into_iter())
            .filter(|&earlier| key_uses[earlier].ty != found.ty)
            .min();
        let Some(earlier) = earlier else {
            continue;
        };
        if declared
            .iter()
            .any(|told| told.at == found.at && told.key == found.key && told.ty == found.ty)
        {
            continue;
        }
        if seen[index].path.is_empty() {
            declared.push(found);
        }
        if reported.insert((seen[index].rejected_at(), found.key.as_str())) {
            seen[index].reject(&seen[earlier], diagnostics);
        }
    }
    types
}

/// GEN-7p: the calls from the instance of `found` out to the first one
/// written outside every generic body, which is the call rejected. Empty
/// where the use itself is written outside every generic body.
fn rejected_path<'a>(program: &Program, found: &'a KeyUse) -> &'a [MakingCall] {
    if found.made_by.is_empty() || !in_generic_body(program, found.at) {
        return &[];
    }
    let outside = found
        .made_by
        .iter()
        .position(|call| !in_generic_body(program, call.at()));
    outside.map_or(&found.made_by, |last| &found.made_by[..=last])
}

/// Whether `at` is in a declaration with generic parameters.
fn in_generic_body(program: &Program, at: Location) -> bool {
    program.modules.iter().any(|module| {
        module
            .declarations
            .iter()
            .zip(&module.details)
            .any(|(declaration, detail)| {
                let Detail::Callable(signature) = detail else {
                    return false;
                };
                let span = declaration.extent(program);
                !signature.generics.is_empty()
                    && declaration.at.file == at.file
                    && (span.start..span.end).contains(&at.span.start)
            })
    })
}

/// The store keys of a call, for later stages.
#[ext(StoreKeys)]
impl Program {
    /// Parameter slots a key reads, including reads reified as literals in an
    /// instance. Their lexical use locations retain the original provenance.
    pub fn store_input_slots(&self, value: &Expr, parameters: &[crate::Parameter]) -> Vec<usize> {
        let declared: HashMap<_, _> = parameters
            .iter()
            .enumerate()
            .map(|(slot, p)| (p.at, slot))
            .collect();
        let mut slots = std::collections::BTreeSet::new();
        value.walk(&mut |part| {
            if let Some(binding) = self.store_binding(part.at) {
                if let Some(slot) = declared.get(binding) {
                    slots.insert(*slot);
                }
            } else if let Some(slot) = declared.get(&part.at) {
                slots.insert(*slot);
            } else if let ExprKind::Local(slot) | ExprKind::Narrowed(slot) = part.kind
                && slot < parameters.len()
            {
                slots.insert(slot);
            }
        });
        slots.into_iter().collect()
    }

    /// Whether `const` parameter `slot` of `declaration` is one of a cycle
    /// whose store key can differ between its calls (TIME-12).
    pub fn store_key_changes(&self, declaration: (usize, usize), slot: usize) -> bool {
        self.changing_store_slots.contains(&(declaration, slot))
    }

    /// Whether this concrete call changes its key on a recursive route.
    /// Unread or bounded-out routes retain the declaration's classification.
    pub fn store_key_changes_in_call(
        &self,
        callee: &Callee,
        arguments: &[CallArgument],
        slot: usize,
    ) -> bool {
        self.store_route(callee, arguments).map_or_else(
            || {
                callee
                    .declaration()
                    .is_some_and(|declaration| self.store_key_changes(declaration, slot))
            },
            |route| route.changing.contains(&slot),
        )
    }

    /// Whether TIME-12 leaves this store key to a recursive operation: the
    /// key of an operation, or an argument that hands a helper with the
    /// store a key its cycle changes, in the declaration or an instance.
    pub fn store_key_at_execution(&self, key: &Expr) -> bool {
        self.is_runtime_store_key(key.at)
    }

    /// A key the source checker can fix without evaluating value code.
    pub fn source_store_key(&self, key: &Expr) -> Option<String> {
        crate::const_inputs::known_store_key(self, key)
    }

    /// The key of a native CAP-6 operation, in its written argument order.
    pub fn store_key_argument<'a>(
        &self,
        callee: &Callee,
        arguments: &'a [CallArgument],
    ) -> Option<&'a Expr> {
        self.store_arguments(callee, arguments).map(|(_, key)| key)
    }

    /// The borrowed store and its key at a native CAP-6 operation.
    pub fn store_arguments<'a>(
        &self,
        callee: &Callee,
        arguments: &'a [CallArgument],
    ) -> Option<(&'a Expr, &'a Expr)> {
        let (module, declaration) = callee.declaration()?;
        if Some(module) != self.core() {
            return None;
        }
        let unit = &self.modules[module];
        let declared = &unit.declarations[declaration];
        // CAP-6, CRUN-8: Core's recorder writes through a private function.
        // Only operators can be deferred, so deferred_key needs no such case.
        let private_put = declared.name == "_store_put"
            && declared.kind == crate::DeclarationKind::NativeFunction(crate::Role::Value)
            && !declared.exported
            && !declared.test_only;
        if !private_put && !store_operation(&declared.name) {
            return None;
        }
        let Detail::Callable(signature) = unit.details.get(declaration)? else {
            return None;
        };
        let store = self.capability_type("global_state")?;
        let argument_for = |matches: &dyn Fn(&crate::Parameter) -> bool| {
            arguments.iter().find_map(|argument| {
                let parameter = signature.parameters.get(argument.parameter?)?;
                matches(parameter).then_some(&argument.value)
            })
        };
        Some((
            argument_for(&|parameter| parameter.ty == store)?,
            argument_for(&|parameter| parameter.constant && parameter.name == "key")?,
        ))
    }
}

/// The key of a Core store call whose candidate awaits concrete types.
pub(crate) fn deferred_key<'a>(
    program: &Program,
    call: &'a crate::values::Selecting,
) -> Option<&'a Expr> {
    let operator = call.operator;
    if Some(operator.module) != program.core() {
        return None;
    }
    let unit = &program.modules[operator.module];
    if !store_operation(&unit.declarations[operator.declaration].name) {
        return None;
    }
    let Detail::Callable(signature) = unit.details.get(operator.declaration)? else {
        return None;
    };
    let store = signature
        .parameters
        .iter()
        .position(|p| p.name == "store")?;
    if call.argument_for(signature, store)?.ty != program.capability_type("global_state")? {
        return None;
    }
    let key = signature.parameters.iter().position(|p| p.name == "key")?;
    call.argument_for(signature, key)
}

fn store_operation(name: &str) -> bool {
    matches!(name, "put" | "get" | "has")
}

/// The native get or put's known key, exact payload type and source place.
fn key_use(
    program: &Program,
    owner: Option<OwnerId>,
    expression: &Expr,
    given: &[(Location, &Argument)],
) -> Option<KeyUse> {
    let ExprKind::Call {
        callee, arguments, ..
    } = &expression.kind
    else {
        return None;
    };
    let key = program.store_key_argument(callee, arguments)?;
    // `V`: the operation's one generic parameter, as the call gives it.
    let ty = match callee {
        Callee::Function { generics, .. } | Callee::Candidate { generics, .. } => {
            match generics.first()? {
                Argument::Type(ty) => substitute_within(ty, given),
                Argument::Constant(_) | Argument::NoResult => return None,
            }
        }
        _ => return None,
    };
    // A type with a part, or a constant, that only an instance knows is
    // compared there. A constant that is not known to be the same as
    // itself has no value to compare.
    let unknown = mentions_any(&ty)
        || type_has_instance_query(&ty)
        || ty.any_part(
            &|part| matches!(part, Type::Unknown | Type::Hole),
            &|constant| constant.value.same(&constant.value) != Some(true),
        );
    if unknown {
        return None;
    }
    Some(KeyUse {
        key: crate::known_constants::known_store_key_in(program, owner, key)?,
        ty,
        at: expression.at,
        made_by: Vec::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::{KeyTypes, same_types};

    /// The types of the key `k`, by the application that uses it.
    fn types(uses: &[(Option<&str>, &str)]) -> KeyTypes {
        let mut all = KeyTypes::new();
        for (application, ty) in uses {
            let known = all.entry("k".into()).or_default();
            let known = known.entry(application.map(String::from)).or_default();
            known.insert((*ty).into());
        }
        all
    }

    /// TIME-12, UNIT-14, TST-13: a case agrees with the surviving source where
    /// no program of the two has a key with two types.
    #[test]
    fn a_case_is_compared_in_each_program() {
        let (p, q) = (Some("p"), Some("q"));
        let known = types(&[(p, "i64"), (q, "str")]);
        for (case, same) in [
            (types(&[(p, "i64")]), true),
            (types(&[(q, "str")]), true),
            (types(&[(p, "str")]), false),
            // The sets are equal, and `p` has both.
            (types(&[(p, "i64"), (p, "str")]), false),
            (types(&[(None, "i64")]), false),
            (types(&[(Some("r"), "bool")]), true),
        ] {
            assert_eq!(same_types(&known, &case), same, "{case:?}");
        }
        assert!(!same_types(&types(&[(None, "i64")]), &types(&[(p, "str")])));
    }
}
