//! Source checks for set elements and dictionary keys that are `f64` or
//! hold `f64` at any depth (TYPE-1: `key.unstable`).
//!
//! Runs after `declared` resolves struct inheritance and fields so named
//! structs and generic applications see their complete fields, and feeds the
//! call, construction, expression, and bounded GEN-7 instance passes in
//! `values`.

use std::collections::{HashMap, HashSet, VecDeque};

use crate::body::{Slot, TermKey};
use hgl_diagnostics::{Category, Diagnostic, Diagnostics, Location};

use crate::declared::{names_one_of, substitute_storage, substitute_within};
use crate::hir::walk_statements;
use crate::type_values::TypeStorageLimit;
use crate::types::{
    Argument, ConstantValue, Detail, GenericKind, KeyTypeInput, NamedKind, Scalar, Signature, Type,
    WrittenType,
};
use crate::values::PackTypes;
use crate::{Program, codes, error};

/// Maximum struct-field nesting depth followed when checking generic struct
/// applications for unstable set/dictionary keys.
const DEPTH: usize = 32;
/// Maximum distinct struct applications visited per fault check.
const APPLICATIONS: usize = 256;
/// Maximum type/constant parts inspected per struct application.
const PARTS: usize = 4096;

/// Summary of whether a type directly holds `f64`, or depends on generic
/// parameters / indexed pack members that could supply one.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct StoredFloats {
    has_float: bool,
    parameters: HashSet<Location>,
    indexed: bool,
    keys: HashSet<Location>,
}

fn key_parameters(key: &ConstantValue) -> HashSet<Location> {
    let found = std::cell::RefCell::new(HashSet::new());
    key.substituted(&|at| {
        found.borrow_mut().insert(at);
        None
    });
    found.into_inner()
}

impl StoredFloats {
    fn include(&mut self, other: Self) {
        self.has_float |= other.has_float;
        self.parameters.extend(other.parameters);
        self.indexed |= other.indexed;
        self.keys.extend(other.keys);
    }

    fn of(ty: &Type, program: &Program, structs: &HashMap<(usize, usize), Self>) -> Self {
        let mut result = Self::default();
        let mut add = |ty: &Type| result.include(Self::of(ty, program, structs));
        match ty {
            Type::Scalar(Scalar::F64) => result.has_float = true,
            Type::Parameter { at, .. } => {
                result.parameters.insert(*at);
            }
            Type::PackMember { key, .. } => {
                result.indexed = true;
                result.keys.extend(key_parameters(&key.value));
            }
            Type::Named {
                module,
                declaration,
                arguments,
                kind: NamedKind::Struct,
                ..
            } => {
                let Some(info) = structs.get(&(*module, *declaration)) else {
                    return result;
                };
                result.has_float = info.has_float;
                result.indexed = info.indexed;
                let Some(Detail::Struct(read)) = program.modules[*module].details.get(*declaration)
                else {
                    return result;
                };
                for key in &info.keys {
                    if let Some(slot) = read.generics.iter().position(|generic| generic.at == *key)
                        && let Some(Argument::Constant(argument)) = arguments.get(slot)
                    {
                        result.keys.extend(key_parameters(&argument.value));
                    }
                }
                for at in &info.parameters {
                    let Some(slot) = read.generics.iter().position(|p| p.at == *at) else {
                        continue;
                    };
                    let range = if matches!(read.generics[slot].kind, GenericKind::Pack { .. }) {
                        slot..arguments.len()
                    } else {
                        slot..slot + 1
                    };
                    for argument in arguments.get(range).unwrap_or(&[]) {
                        if let Argument::Type(ty) = argument {
                            result.include(Self::of(ty, program, structs));
                        }
                    }
                }
            }
            Type::Tuple(elements) => elements.iter().for_each(&mut add),
            Type::List { element, .. }
            | Type::Set(element)
            | Type::Nullable(element)
            | Type::StripNull(element)
            | Type::Expansion {
                pattern: element, ..
            } => add(element),
            Type::Delta(element) => match element.as_ref() {
                Type::Atomic(inner) => add(inner),
                _ => add(element),
            },
            Type::Dict { key, value }
            | Type::Result {
                value: key,
                error: value,
            } => {
                add(key);
                add(value);
            }
            // Non-ordinary types (`atomic`, `rolling_window`, `signal`, `endpoint`,
            // `trace`, `function`) are rejected in key positions by TYPE-12/TYPE-9
            // and do not trigger secondary `key.unstable` reports here.
            Type::Atomic(_)
            | Type::RollingWindow { .. }
            | Type::Endpoint(_)
            | Type::Trace { .. }
            | Type::Function(_)
            | Type::Named { .. }
            | Type::Scalar(_)
            | Type::Signal
            | Type::Error
            | Type::ErrorContext
            | Type::TypeValue
            | Type::Unknown => {}
        }
        result
    }
}

/// Cached fixed-point summary of which structs directly or generically hold `f64`.
#[derive(Debug, Clone)]
pub(crate) struct FloatStorage {
    structs: HashMap<(usize, usize), StoredFloats>,
}

impl FloatStorage {
    fn new(program: &Program) -> Self {
        let mut structs = HashMap::new();
        loop {
            let mut changed = false;
            for (module, unit) in program.modules.iter().enumerate() {
                for (declaration, detail) in unit.details.iter().enumerate() {
                    let Detail::Struct(read) = detail else {
                        continue;
                    };
                    let mut next = StoredFloats::default();
                    for field in &read.members {
                        next.include(StoredFloats::of(&field.ty, program, &structs));
                    }
                    if structs.get(&(module, declaration)) != Some(&next) {
                        structs.insert((module, declaration), next);
                        changed = true;
                    }
                }
            }
            if !changed {
                break;
            }
        }
        Self { structs }
    }

    fn holds(&self, program: &Program, ty: &Type) -> Result<bool, TypeStorageLimit> {
        let mut pending = VecDeque::from([ty.clone()]);
        let mut seen = HashSet::new();
        let mut unbound = HashSet::new();
        let mut instances = 0;
        while let Some(ty) = pending.pop_front() {
            let summary = StoredFloats::of(&ty, program, &self.structs);
            if summary.has_float {
                return Ok(true);
            }
            if !summary.indexed {
                continue;
            }
            match ty {
                Type::Named {
                    name,
                    module,
                    declaration,
                    arguments,
                    kind: NamedKind::Struct,
                } => {
                    let Detail::Struct(read) = &program.modules[module].details[declaration] else {
                        continue;
                    };
                    let mut state = arguments.clone();
                    for (generic, argument) in read.generics.iter().zip(&mut state) {
                        if matches!(generic.kind, GenericKind::Value(_))
                            && !self.structs[&(module, declaration)]
                                .keys
                                .contains(&generic.at)
                        {
                            *argument = Argument::Constant(crate::Constant {
                                text: "0".to_string(),
                                value: ConstantValue::Int(0),
                            });
                        }
                    }
                    let key = crate::values::bounded_instance_key(
                        (module, declaration),
                        &state,
                        &[],
                        &[],
                    )
                    .ok_or(TypeStorageLimit)?;
                    let state = Type::Named {
                        name,
                        module,
                        declaration,
                        arguments: state,
                        kind: NamedKind::Struct,
                    };
                    if state.identity().is_some() {
                        if !seen.insert(key) {
                            continue;
                        }
                    } else if !unbound.insert((module, declaration)) {
                        continue;
                    }
                    instances += 1;
                    if instances > crate::INSTANCES {
                        return Err(TypeStorageLimit);
                    }
                    let map: Vec<_> = read
                        .generics
                        .iter()
                        .take_while(|generic| !matches!(generic.kind, GenericKind::Pack { .. }))
                        .map(|generic| generic.at)
                        .zip(&arguments)
                        .collect();
                    let slot = |at| {
                        read.generics.iter().position(|generic| {
                            generic.at == at && matches!(generic.kind, GenericKind::Pack { .. })
                        })
                    };
                    let pack = |at| -> Option<Vec<Type>> {
                        arguments
                            .get(slot(at)?..)?
                            .iter()
                            .map(|argument| match argument {
                                Argument::Type(ty) => Some(ty.clone()),
                                _ => None,
                            })
                            .collect()
                    };
                    let member = |at, _: &str, key: &crate::Constant| {
                        let ConstantValue::Int(index) = key.value else {
                            return None;
                        };
                        let index = slot(at)?.checked_add(usize::try_from(index).ok()?)?;
                        match arguments.get(index)? {
                            Argument::Type(ty) => Some(ty.clone()),
                            _ => None,
                        }
                    };
                    let weight = arguments
                        .iter()
                        .map(|argument| match argument {
                            Argument::Type(ty) => crate::declared::weight(ty),
                            _ => 1,
                        })
                        .sum::<usize>()
                        .max(1);
                    for field in &read.members {
                        pending.push_back(
                            substitute_storage(&field.ty, &map, &member, &pack, weight)
                                .ok_or(TypeStorageLimit)?,
                        );
                    }
                }
                Type::Tuple(types) => pending.extend(types),
                Type::List { element, .. } | Type::Set(element) | Type::Nullable(element) => {
                    pending.push_back(*element)
                }
                Type::Delta(element) => match *element {
                    Type::Atomic(inner) => pending.push_back(*inner),
                    other => pending.push_back(other),
                },
                Type::Dict { key, value }
                | Type::Result {
                    value: key,
                    error: value,
                } => {
                    pending.push_back(*key);
                    pending.push_back(*value);
                }
                _ => {}
            }
        }
        Ok(false)
    }
}

impl Program {
    /// True when `ty` is `f64` or an ordinary value type that holds `f64` at
    /// any depth (TYPE-1).
    pub(crate) fn holds_unstable_float(&self, ty: &Type) -> Result<bool, TypeStorageLimit> {
        let storage = self
            .float_key_storage
            .get_or_init(|| FloatStorage::new(self));
        storage.holds(self, ty)
    }
}

fn holds_or_report(
    program: &Program,
    ty: &Type,
    at: Location,
    diagnostics: &mut Diagnostics,
) -> bool {
    match program.holds_unstable_float(ty) {
        Ok(holds) => holds,
        Err(_) => {
            if !diagnostics.as_slice().iter().any(|report| {
                report.primary == at
                    && report.code == hgl_diagnostics::Code::Catalogued(codes::INSTANCE_LIMIT)
            }) {
                diagnostics.emit(error(
                    Category::Type,
                    codes::INSTANCE_LIMIT,
                    at,
                    format!(
                        "checking stored generic types exceeds the compiler's {}-instance or \
                         type-size bound",
                        crate::INSTANCES
                    ),
                    "GEN-13",
                ));
            }
            false
        }
    }
}

fn key_message(ty: &Type, dict: bool) -> String {
    let what = if dict {
        "a dictionary's key"
    } else {
        "a set's element"
    };
    if *ty == Type::Scalar(Scalar::F64) {
        format!("{what} cannot be `f64`")
    } else {
        format!("{what} cannot be `{ty}`, which holds `f64`")
    }
}

fn key_diagnostic(at: Location, ty: &Type, dict: bool) -> Diagnostic {
    error(
        Category::Type,
        codes::KEY_UNSTABLE,
        at,
        key_message(ty, dict),
        "TYPE-1",
    )
}

/// Checks every written `set<E>`, `dict<K, V>`, generic struct application,
/// and `instantiate` request in the program once struct fields are finalized.
pub(crate) fn check_declared(program: &Program, diagnostics: &mut Diagnostics) {
    let store = &program.body_tree;
    for module in &program.modules {
        let files: HashMap<_, _> = module
            .files
            .iter()
            .enumerate()
            .map(|(index, file)| (file.file, index))
            .collect();
        let mut inputs: Vec<&KeyTypeInput> = module.key_type_inputs.iter().collect();
        // Check innermost spans first so `set<set<f64>>` reports the inner `f64`
        // without cascading onto the outer `set<f64>`.
        inputs.sort_by_key(|input| {
            (
                files.get(&input.at.file).copied(),
                input.at.span.end.saturating_sub(input.at.span.start),
                input.at.span.start,
            )
        });
        let mut rejected: Vec<Location> = Vec::new();
        // #1649: a rejected input inside this one, by owner and preorder.
        let mut rejected_inputs: Vec<TermKey> = Vec::new();
        let mut pending: Vec<Diagnostic> = Vec::new();
        for input in inputs {
            if rejected_inputs
                .iter()
                .any(|&inner| store.contains_term(store.term_site(input.key), inner))
            {
                continue;
            }
            if holds_or_report(program, &input.ty, input.at, diagnostics) {
                rejected.push(input.at);
                rejected_inputs.push(input.key);
                pending.push(key_diagnostic(input.at, &input.ty, input.dict));
            }
        }
        let mut applications: Vec<&WrittenType> = module
            .struct_applications
            .iter()
            .map(|(_, written)| written)
            .collect();
        applications.sort_by_key(|written| {
            (
                files.get(&written.at.file).copied(),
                written.at.span.start,
                written.at.span.end,
            )
        });
        applications.dedup_by_key(|written| written.at);
        for written in applications {
            if rejected.contains(&written.at) {
                continue;
            }
            if let Some(fault) = struct_key_fault(program, &written.ty, &[], 0, &mut Vec::new()) {
                rejected.push(written.at);
                pending.push(fault.report(written.at, &format!("`{}`", written.ty), None));
            }
        }
        pending.sort_by_key(|report| {
            (
                files.get(&report.primary.file).copied(),
                report.primary.span.start,
                report.primary.span.end,
            )
        });
        for report in pending {
            diagnostics.emit(report);
        }
    }
}

/// Checks explicit `instantiate` requests once `values` has populated function
/// bodies and inferred key expressions (TYPE-1).
pub(crate) fn check_instantiations(program: &Program, diagnostics: &mut Diagnostics) {
    for module in &program.modules {
        for check in &module.instantiation_checks {
            if diagnostics.as_slice().iter().any(|existing| {
                existing.code == hgl_diagnostics::Code::Catalogued(codes::KEY_UNSTABLE)
                    && existing.primary.file == check.at.file
                    && check.at.span.start <= existing.primary.span.start
                    && existing.primary.span.end <= check.at.span.end
            }) {
                continue;
            }
            let Some(Detail::Callable(signature)) = program
                .modules
                .get(check.callee.0)
                .and_then(|unit| unit.details.get(check.callee.1))
            else {
                continue;
            };
            let callee = &program.modules[check.callee.0].declarations[check.callee.1];
            let fixed_count = signature
                .generics
                .iter()
                .position(|generic| matches!(generic.kind, GenericKind::Pack { .. }))
                .unwrap_or(signature.generics.len());
            let fixed_own: Vec<Location> = signature.generics[..fixed_count]
                .iter()
                .map(|generic| generic.at)
                .collect();
            let fixed_args = &check.arguments[..fixed_count.min(check.arguments.len())];
            let (map, type_packs) = split_generic_arguments(&signature.generics, &check.arguments);
            let mut report = Diagnostics::new();
            call_keys(
                program,
                (check.at, &callee.name),
                signature,
                (&fixed_own, fixed_args, &type_packs),
                &mut report,
            );
            if let Some(first) = report.as_slice().first() {
                if !diagnostics.as_slice().contains(first) {
                    diagnostics.emit(first.clone());
                }
                continue;
            }
            let packs = PackTypes::new(&signature.generics, &type_packs);
            let mut body_reports = Diagnostics::new();
            instance_key_types(
                program,
                check.callee,
                |ty| packs.project(ty, &map).ok(),
                true,
                &mut body_reports,
            );
            for mut body_report in body_reports.as_slice().iter().cloned() {
                if body_report.primary != check.at {
                    let body_at = body_report.primary;
                    body_report.primary = check.at;
                    if !body_report
                        .related
                        .iter()
                        .any(|label| label.location == body_at)
                    {
                        body_report =
                            body_report.with_related(body_at, "the instance's body rejects here");
                    }
                }
                if !diagnostics.as_slice().iter().any(|existing| {
                    existing.code == body_report.code && existing.primary == check.at
                }) {
                    diagnostics.emit(body_report);
                }
            }
        }
    }
}

/// Checks a generic struct construction whose type arguments were inferred
/// (such as `Keyed(keys: [1.0])`). Returns `true` when the constructed type
/// still mentions a generic parameter or pack member and must be rechecked per
/// instance.
pub(crate) fn check_struct_application(
    program: &Program,
    ty: &Type,
    at: Location,
    diagnostics: &mut Diagnostics,
) -> bool {
    if let Some(fault) = struct_key_fault(program, ty, &[], 0, &mut Vec::new()) {
        diagnostics.emit(fault.report(at, &format!("`{ty}`"), None));
        return false;
    }
    names_a_parameter(ty)
}

/// Checks an unannotated `{...}` set or `{k: v}` dictionary expression whose
/// type was inferred from its entries. Returns `true` when the key/element type
/// still mentions a generic parameter or pack member and must be rechecked per
/// instance.
pub(crate) fn check_inferred_key(
    program: &Program,
    ty: &Type,
    at: Location,
    diagnostics: &mut Diagnostics,
) -> bool {
    let (key, dict) = match ty {
        Type::Set(element) => (element.as_ref(), false),
        Type::Dict { key, .. } => (key.as_ref(), true),
        _ => return false,
    };
    if key.any_part(
        &|part| matches!(part, Type::Parameter { .. } | Type::PackMember { .. }),
        &|_| false,
    ) {
        return true;
    }
    if holds_or_report(program, key, at, diagnostics) {
        diagnostics.emit(key_diagnostic(at, key, dict));
    }
    false
}

/// Checks a call's parameter and result types once its generic arguments and
/// type packs are resolved.
pub(crate) fn call_keys(
    program: &Program,
    (at, callee): (Location, &str),
    signature: &Signature,
    (own, given, type_packs): (&[Location], &[Argument], &[crate::hir::TypePackArgument]),
    diagnostics: &mut Diagnostics,
) {
    if signature.generics.is_empty() {
        return;
    }
    let map: Vec<(Location, &Argument)> = own.iter().copied().zip(given).collect();
    let packs = PackTypes::new(&signature.generics, type_packs);
    let what = format!("this call of `{callee}`");
    for parameter in &signature.parameters {
        if let Some(fault) =
            signature_key_fault(program, &parameter.ty, own, (&map, &packs), &mut Vec::new())
        {
            let place = format!("its parameter `{}`", parameter.name);
            diagnostics.emit(fault.report(at, &what, Some(&place)));
            return;
        }
    }
    if let Some(result) = &signature.result
        && let Some(fault) =
            signature_key_fault(program, result, own, (&map, &packs), &mut Vec::new())
    {
        diagnostics.emit(fault.report(at, &what, Some("its result")));
    }
}

/// Generic declarations whose body (or forwarded signature) forms a `set` or
/// `dict` key depending on generic parameters or packs.
pub(crate) fn instance_declarations(program: &Program) -> Vec<(usize, usize)> {
    let mut declarations = Vec::new();
    for (module, unit) in program.modules.iter().enumerate() {
        for declaration in 0..unit.declarations.len() {
            let generic = matches!(
                unit.details.get(declaration),
                Some(Detail::Callable(signature)) if !signature.generics.is_empty()
            ) || matches!(
                unit.details.get(declaration),
                Some(Detail::Struct(read)) if !read.generics.is_empty()
            );
            if !generic {
                continue;
            }
            if program.has_inferred_key_exprs((module, declaration))
                || declaration_key_inputs(program, (module, declaration))
                    .any(|input| names_a_parameter(&input.ty))
                || declaration_struct_applications(program, (module, declaration))
                    .any(|(_, written)| names_a_parameter(&written.ty))
            {
                declarations.push((module, declaration));
            }
        }
    }
    declarations
}

/// Checks `set<E>`, `dict<K, V>`, generic struct applications, and inferred
/// `{...}` / `{k: v}` expressions inside an instantiated generic declaration.
pub(crate) fn instance_key_types(
    program: &Program,
    declaration: (usize, usize),
    project: impl Fn(&Type) -> Option<Type>,
    check_signature: bool,
    diagnostics: &mut Diagnostics,
) {
    let unit = &program.modules[declaration.0];
    let declared = &unit.declarations[declaration.1];
    let store = &program.body_tree;
    let body = store.owner(declared.typing_owner());
    let in_body = |key: TermKey| body.parents.root(key.term()) == Some(Slot::Body);
    let mut rejected: Vec<Location> = Vec::new();
    // #1649: a rejected input inside this one, by owner and preorder.
    let mut rejected_inputs: Vec<TermKey> = Vec::new();

    let mut inputs: Vec<&KeyTypeInput> = declaration_key_inputs(program, declaration)
        .filter(|input| check_signature || in_body(input.key))
        .collect();
    inputs.sort_by_key(|input| {
        (
            input.at.span.end.saturating_sub(input.at.span.start),
            input.at.span.start,
        )
    });
    for input in inputs {
        if holds_or_report(program, &input.ty, input.at, diagnostics) {
            // Concrete errors at the declaration were already reported.
            continue;
        }
        if rejected_inputs
            .iter()
            .any(|&inner| store.contains_term(store.term_site(input.key), inner))
        {
            continue;
        }
        if let Some(projected) = project(&input.ty)
            && holds_or_report(program, &projected, input.at, diagnostics)
        {
            rejected.push(input.at);
            rejected_inputs.push(input.key);
            diagnostics.emit(key_diagnostic(input.at, &projected, input.dict));
        }
    }

    for (key, written) in declaration_struct_applications(program, declaration) {
        if !check_signature && !in_body(*key) {
            continue;
        }
        if rejected.contains(&written.at) || !names_a_parameter(&written.ty) {
            continue;
        }
        if let Some(projected) = project(&written.ty)
            && let Some(fault) = struct_key_fault(program, &projected, &[], 0, &mut Vec::new())
        {
            rejected.push(written.at);
            diagnostics.emit(fault.report(written.at, &format!("`{projected}`"), None));
        }
    }

    if let Some(sites) = program.inferred_key_exprs_of(declaration)
        && let Some(Some(body)) = unit.bodies.get(declaration.1)
    {
        let site_set: HashSet<TermKey> = sites.iter().copied().collect();
        let owner = declared.typing_owner();
        walk_statements(&body.statements, &mut |expression| {
            if rejected.contains(&expression.at)
                || !program
                    .term_key_at(owner, expression.at)
                    .is_some_and(|key| site_set.contains(&key))
            {
                return;
            }
            if let Some(projected) = project(&expression.ty) {
                match &projected {
                    Type::Set(element) => {
                        if holds_or_report(program, element, expression.at, diagnostics) {
                            rejected.push(expression.at);
                            diagnostics.emit(key_diagnostic(expression.at, element, false));
                        }
                    }
                    Type::Dict { key, .. } => {
                        if holds_or_report(program, key, expression.at, diagnostics) {
                            rejected.push(expression.at);
                            diagnostics.emit(key_diagnostic(expression.at, key, true));
                        }
                    }
                    Type::Named {
                        kind: NamedKind::Struct,
                        ..
                    } => {
                        if let Some(fault) =
                            struct_key_fault(program, &projected, &[], 0, &mut Vec::new())
                        {
                            rejected.push(expression.at);
                            diagnostics.emit(fault.report(
                                expression.at,
                                &format!("`{projected}`"),
                                None,
                            ));
                        }
                    }
                    _ => {}
                }
            }
        });
    }
}

fn declaration_key_inputs(
    program: &Program,
    (module, declaration): (usize, usize),
) -> impl Iterator<Item = &KeyTypeInput> {
    let unit = &program.modules[module];
    let declared = &unit.declarations[declaration];
    let owner = declared.typing_owner();
    unit.key_type_inputs
        .iter()
        .filter(move |input| input.key.owner() == owner)
}

fn declaration_struct_applications(
    program: &Program,
    (module, declaration): (usize, usize),
) -> impl Iterator<Item = &(TermKey, WrittenType)> {
    let unit = &program.modules[module];
    let owner = unit.declarations[declaration].typing_owner();
    unit.struct_applications
        .iter()
        .filter(move |(key, _)| key.owner() == owner)
}

struct KeyFault {
    path: Vec<String>,
    holder: Type,
    dict: bool,
    key: Type,
}

impl KeyFault {
    fn report(&self, at: Location, what: &str, place: Option<&str>) -> Diagnostic {
        let field = (!self.path.is_empty()).then(|| format!("`{}`", self.path.join(".")));
        let place = match (place, field) {
            (Some(place), Some(field)) => format!("{place}'s field {field}"),
            (Some(place), None) => place.to_string(),
            (None, Some(field)) => field,
            (None, None) => "a type".to_string(),
        };
        let detail = key_message(&self.key, self.dict);
        error(
            Category::Type,
            codes::KEY_UNSTABLE,
            at,
            format!("{what} makes {place} a `{}`: {detail}", self.holder),
            "TYPE-1",
        )
    }
}

fn parts(ty: &Type) -> Vec<&Type> {
    match ty {
        Type::Named { arguments, .. } => arguments
            .iter()
            .filter_map(|argument| match argument {
                Argument::Type(ty) => Some(ty),
                Argument::Constant(_) | Argument::NoResult => None,
            })
            .collect(),
        Type::Tuple(elements) => elements.iter().collect(),
        Type::List { element, .. }
        | Type::Set(element)
        | Type::Nullable(element)
        | Type::StripNull(element)
        | Type::Expansion {
            pattern: element, ..
        } => {
            vec![element]
        }
        Type::Delta(element) => match element.as_ref() {
            Type::Atomic(inner) => vec![inner],
            _ => vec![element],
        },
        Type::Dict { key, value } => vec![key, value],
        Type::Result { value, error } => vec![value, error],
        Type::Function(function) => function.types().collect(),
        Type::Atomic(_)
        | Type::RollingWindow { .. }
        | Type::Endpoint(_)
        | Type::Trace { .. }
        | Type::TypeValue
        | Type::Scalar(_)
        | Type::Parameter { .. }
        | Type::PackMember { .. }
        | Type::Signal
        | Type::Error
        | Type::ErrorContext
        | Type::Unknown => Vec::new(),
    }
}

fn names_a_parameter(ty: &Type) -> bool {
    ty.any_part(
        &|part| matches!(part, Type::Parameter { .. } | Type::PackMember { .. }),
        &|constant| symbolic(&constant.value),
    )
}

fn symbolic(value: &ConstantValue) -> bool {
    match value {
        ConstantValue::Parameter { .. } => true,
        ConstantValue::Unary(_, operand) | ConstantValue::Constructed { from: operand, .. } => {
            symbolic(operand)
        }
        ConstantValue::Binary(_, left, right) => symbolic(left) || symbolic(right),
        ConstantValue::List(values) | ConstantValue::Tuple(values) => values.iter().any(symbolic),
        _ => false,
    }
}

fn too_large(ty: &Type) -> bool {
    let count = std::cell::Cell::new(0usize);
    ty.any_part(
        &|_| {
            count.set(count.get() + 1);
            count.get() > PARTS
        },
        &|constant| {
            count.set(count.get().saturating_add(value_parts(&constant.value)));
            count.get() > PARTS
        },
    )
}

fn value_parts(value: &ConstantValue) -> usize {
    1 + match value {
        ConstantValue::Str(text) => text.len(),
        ConstantValue::Unary(_, operand) | ConstantValue::Constructed { from: operand, .. } => {
            value_parts(operand)
        }
        ConstantValue::Binary(_, left, right) => {
            value_parts(left).saturating_add(value_parts(right))
        }
        ConstantValue::List(values) | ConstantValue::Tuple(values) => values
            .iter()
            .map(value_parts)
            .fold(0, usize::saturating_add),
        _ => 0,
    }
}

fn depends_on_own(ty: &Type, own: &[Location]) -> bool {
    names_one_of(ty, own)
        || ty.any_part(&|part| matches!(part, Type::PackMember { .. }), &|_| false)
}

fn split_generic_arguments<'a>(
    generics: &'a [crate::types::GenericParameter],
    arguments: &'a [Argument],
) -> (
    Vec<(Location, &'a Argument)>,
    Vec<crate::hir::TypePackArgument>,
) {
    let fixed_count = generics
        .iter()
        .position(|generic| matches!(generic.kind, GenericKind::Pack { .. }))
        .unwrap_or(generics.len());
    let map: Vec<(Location, &Argument)> = generics[..fixed_count]
        .iter()
        .map(|generic| generic.at)
        .zip(arguments)
        .collect();
    let type_packs = if fixed_count < generics.len() && arguments.len() >= fixed_count {
        let types: Option<Vec<Type>> = arguments[fixed_count..]
            .iter()
            .map(|arg| match arg {
                Argument::Type(ty) => Some(ty.clone()),
                _ => None,
            })
            .collect();
        types
            .map(|types| vec![crate::hir::TypePackArgument::positional(fixed_count, types)])
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    (map, type_packs)
}

fn struct_key_fault(
    program: &Program,
    application: &Type,
    path: &[String],
    depth: usize,
    seen: &mut Vec<Type>,
) -> Option<KeyFault> {
    let Type::Named {
        module,
        declaration,
        arguments,
        kind: NamedKind::Struct,
        ..
    } = application
    else {
        return None;
    };
    if depth >= DEPTH || seen.len() >= APPLICATIONS || seen.contains(application) {
        return None;
    }
    if depth > 0 && (names_a_parameter(application) || too_large(application)) {
        return None;
    }
    seen.push(application.clone());
    let Some(Detail::Struct(read)) = program.modules.get(*module)?.details.get(*declaration) else {
        return None;
    };
    let own: Vec<Location> = read.generics.iter().map(|generic| generic.at).collect();
    let (map, packs_vec) = split_generic_arguments(&read.generics, arguments);
    let packs = PackTypes::new(&read.generics, &packs_vec);
    read.members.iter().find_map(|member| {
        let mut path = path.to_vec();
        path.push(member.name.clone());
        key_fault_in(
            program,
            &member.ty,
            (&map, &packs, &own),
            (&path, depth + 1),
            seen,
        )
    })
}

fn signature_key_fault(
    program: &Program,
    declared: &Type,
    own: &[Location],
    (map, packs): (&[(Location, &Argument)], &PackTypes<'_>),
    seen: &mut Vec<Type>,
) -> Option<KeyFault> {
    key_fault_in(program, declared, (map, packs, own), (&[], 0), seen)
}

fn project_type(ty: &Type, map: &[(Location, &Argument)], packs: &PackTypes<'_>) -> Type {
    packs
        .project(ty, map)
        .unwrap_or_else(|_| substitute_within(ty, map))
}

fn key_fault_in(
    program: &Program,
    declared: &Type,
    (map, packs, own): (&[(Location, &Argument)], &PackTypes<'_>, &[Location]),
    (path, depth): (&[String], usize),
    seen: &mut Vec<Type>,
) -> Option<KeyFault> {
    match declared {
        Type::Set(element) if depends_on_own(element, own) => {
            let projected = project_type(element, map, packs);
            if program.holds_unstable_float(&projected).unwrap_or(false) {
                return Some(KeyFault {
                    path: path.to_vec(),
                    holder: Type::Set(Box::new(projected.clone())),
                    dict: false,
                    key: projected,
                });
            }
        }
        Type::Dict { key, value } if depends_on_own(key, own) => {
            let projected_key = project_type(key, map, packs);
            if program
                .holds_unstable_float(&projected_key)
                .unwrap_or(false)
            {
                let projected_value = project_type(value, map, packs);
                return Some(KeyFault {
                    path: path.to_vec(),
                    holder: Type::Dict {
                        key: Box::new(projected_key.clone()),
                        value: Box::new(projected_value),
                    },
                    dict: true,
                    key: projected_key,
                });
            }
        }
        Type::Named {
            kind: NamedKind::Struct,
            ..
        } if depends_on_own(declared, own) => {
            if let Some(found) = parts(declared).into_iter().find_map(|part| {
                key_fault_in(program, part, (map, packs, own), (path, depth), seen)
            }) {
                return Some(found);
            }
            let application = project_type(declared, map, packs);
            return struct_key_fault(program, &application, path, depth, seen);
        }
        _ => {}
    }
    parts(declared)
        .into_iter()
        .find_map(|part| key_fault_in(program, part, (map, packs, own), (path, depth), seen))
}
