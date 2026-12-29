//! Source checks for set elements and dictionary keys that are `f64` or
//! hold `f64` at any depth (TYPE-1: `key.unstable`).
//!
//! Runs after `declared` resolves struct inheritance and fields so named
//! structs and generic applications see their complete fields, and feeds the
//! call, construction, expression, and bounded GEN-7 instance passes in
//! `values`.

use crate::declared::{MemberTypes, parents_above};
use easy_ext::ext;
use std::collections::{HashMap, HashSet, VecDeque};

use crate::body::{OwnerId, Site, Slot, TermKey};
use hgl_diagnostics::{Category, Diagnostic, Diagnostics, Location};

use crate::declared::{names_one_of, substitute_within};
use crate::hir::walk_statements;
use crate::layout_queries::{
    AppliedStructs, LayoutChecks, body_types, field_and_parent_types, program_types,
    signature_types,
};
use crate::pack_types::PackTypes;
use crate::program_tables::FloatUse::{Update, Whole};
use crate::program_tables::{FloatStorage, FloatUse, StoredFloats};
use crate::type_facts::symbolic;
use crate::type_parts::key_parameters;
use crate::type_values::TypeStorageLimit;
use crate::types::{
    Argument, ConstantValue, Detail, GenericKind, KeyTypeInput, NamedKind, Scalar, Signature,
    StructType, Type, WrittenType,
};
use crate::{Program, codes, error};

/// TYPE-1, TYPE-16a,c. A struct field, list element, dictionary value or
/// tuple position publishes its own delta. Window arrivals, atomic payloads,
/// set elements and dictionary keys are carried whole. Use the same edges
/// for the summary and for the walk that resolves indexed pack members.
fn stored_parts(ty: &Type, usage: FloatUse, mut visit: impl FnMut(&Type, FloatUse)) {
    match ty {
        Type::Delta(inner) => visit(inner, Update),
        Type::Atomic(inner) | Type::RollingWindow { value: inner, .. } if usage == Update => {
            visit(inner, Whole);
        }
        Type::Tuple(elements) => elements.iter().for_each(|ty| visit(ty, usage)),
        Type::List { element, .. }
        | Type::Nullable(element)
        | Type::StripNull(element)
        | Type::Expansion {
            pattern: element, ..
        } => visit(element, usage),
        Type::Set(element) => visit(element, Whole),
        Type::Dict { key, value } => {
            visit(key, Whole);
            visit(value, usage);
        }
        Type::Result { value, error } => {
            visit(value, Whole);
            visit(error, Whole);
        }
        _ => {}
    }
}

/// What floats a type stores.
#[ext(StoredFloatReads)]
impl StoredFloats {
    fn include(&mut self, other: Self) {
        self.has_float |= other.has_float;
        self.parameters.extend(other.parameters);
        self.indexed |= other.indexed;
        self.keys.extend(other.keys);
    }

    fn of(ty: &Type, usage: FloatUse, program: &Program, storage: &FloatStorage) -> Self {
        let mut result = Self::default();
        match ty {
            Type::Scalar(Scalar::F64) => result.has_float = true,
            Type::Parameter { at, .. } => {
                result.parameters.insert((*at, usage));
            }
            Type::PackMember { key, .. } => {
                result.indexed = true;
                result.keys.extend(key_parameters(&key.value));
            }
            Type::Named {
                widths,
                module,
                declaration,
                arguments,
                kind: NamedKind::Struct,
                ..
            } => {
                let Some(info) = storage.structs.get(&(*module, *declaration, usage)) else {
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
                        && let [Argument::Constant(argument)] =
                            read.taken_in(slot, arguments, widths.as_deref())
                    {
                        result.keys.extend(key_parameters(&argument.value));
                    }
                }
                for &(at, used) in &info.parameters {
                    let Some(slot) = read.generics.iter().position(|p| p.at == at) else {
                        continue;
                    };
                    for argument in read.taken_in(slot, arguments, widths.as_deref()) {
                        if let Argument::Type(ty) = argument {
                            result.include(Self::of(ty, used, program, storage));
                        }
                    }
                }
            }
            _ => stored_parts(ty, usage, |part, used| {
                result.include(Self::of(part, used, program, storage));
            }),
        }
        result
    }
}

/// What floats each struct stores.
#[ext(FloatStorageReads)]
impl FloatStorage {
    fn new(program: &Program) -> Self {
        let mut storage = Self {
            structs: HashMap::new(),
        };
        loop {
            let mut changed = false;
            for (module, unit) in program.modules.iter().enumerate() {
                for (declaration, detail) in unit.details.iter().enumerate() {
                    let Detail::Struct(read) = detail else {
                        continue;
                    };
                    for usage in [Whole, Update] {
                        let mut next = StoredFloats::default();
                        for field in &read.members {
                            next.include(StoredFloats::of(&field.ty, usage, program, &storage));
                        }
                        let key = (module, declaration, usage);
                        if storage.structs.get(&key) != Some(&next) {
                            storage.structs.insert(key, next);
                            changed = true;
                        }
                    }
                }
            }
            if !changed {
                break;
            }
        }
        storage
    }

    fn holds(&self, program: &Program, ty: &Type) -> Result<bool, TypeStorageLimit> {
        let mut pending = VecDeque::from([(ty.clone(), Whole)]);
        let mut seen = HashSet::new();
        let mut unbound = HashSet::new();
        let mut instances = 0;
        while let Some((ty, usage)) = pending.pop_front() {
            let summary = StoredFloats::of(&ty, usage, program, self);
            if summary.has_float {
                return Ok(true);
            }
            if !summary.indexed {
                continue;
            }
            match ty {
                Type::Named {
                    widths,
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
                            && !self.structs[&(module, declaration, usage)]
                                .keys
                                .contains(&generic.at)
                        {
                            *argument = Argument::Constant(crate::Constant {
                                text: "0".to_string(),
                                value: ConstantValue::Int(0),
                            });
                        }
                    }
                    let key = crate::instance_set::bounded_instance_key(
                        (module, declaration),
                        &state,
                        &[],
                        &[],
                    )
                    .ok_or(TypeStorageLimit)?;
                    let state = Type::Named {
                        widths: widths.clone(),
                        name,
                        module,
                        declaration,
                        arguments: state,
                        kind: NamedKind::Struct,
                    };
                    if state.identity().is_some() {
                        if !seen.insert((key, usage, widths.clone())) {
                            continue;
                        }
                    } else if !unbound.insert((module, declaration, usage)) {
                        continue;
                    }
                    instances += 1;
                    if instances > crate::INSTANCES {
                        return Err(TypeStorageLimit);
                    }
                    for projected in program.project_storage(read, &arguments, widths.as_deref()) {
                        pending.push_back((projected.ok_or(TypeStorageLimit)?, usage));
                    }
                }
                _ => stored_parts(&ty, usage, |part, used| {
                    pending.push_back((part.clone(), used))
                }),
            }
        }
        Ok(false)
    }
}

/// Whether a key can hold a float that is not equal to itself.
#[ext(UnstableFloats)]
impl Program {
    /// True when `ty` is `f64` or an ordinary value type that holds `f64` at
    /// any depth (TYPE-1).
    pub(crate) fn holds_unstable_float(&self, ty: &Type) -> Result<bool, TypeStorageLimit> {
        let storage = self.float_key_storage.made_by(|| FloatStorage::new(self));
        storage.holds(self, ty)
    }
}

/// TYPE-1: a key's concrete struct can be visible before it is widened.
pub(crate) fn check_key_value(
    program: &Program,
    expected: &Type,
    value: &crate::hir::Expr,
    rule: &'static str,
    diagnostics: &mut Diagnostics,
) {
    use crate::hir::ExprKind;

    if let ExprKind::Widen(inner) = &value.kind {
        check_key_value(program, expected, inner, rule, diagnostics);
        return;
    }
    let expected = crate::services::value_type(expected);
    let actual = crate::services::value_type(&value.ty);
    let expected = match expected {
        Type::Nullable(inner) => inner.as_ref(),
        other => other,
    };
    let mut check = |ty: &Type, part: &crate::hir::Expr| {
        check_key_value(program, ty, part, rule, diagnostics);
    };
    match (expected, &value.kind) {
        (Type::Tuple(types), ExprKind::Tuple(entries)) => {
            for (ty, entry) in types.iter().zip(entries) {
                check(ty, entry);
            }
        }
        (Type::List { element, .. } | Type::Set(element), ExprKind::Sequence(entries)) => {
            for entry in entries {
                check(element, entry);
            }
        }
        (Type::List { element, .. }, ExprKind::ListComprehension { entry, .. }) => {
            check(element, entry);
        }
        (Type::Dict { key, value }, ExprKind::Pairs(entries)) => {
            for (index, entry) in entries {
                check(key, index);
                check(value, entry);
            }
        }
        (Type::Result { value, error }, ExprKind::Tagged { success, payload }) => {
            check(if *success { value } else { error }, payload);
        }
        (_, ExprKind::Construct { arguments, .. }) if expected == actual => {
            if let Some(fields) = program.field_types(expected) {
                for argument in arguments {
                    if let Some(ty) = argument.parameter.and_then(|index| fields.get(index)) {
                        check(ty, &argument.value);
                    }
                }
            }
        }
        (_, kind) => {
            if let Some(parts) = kind.branch_values() {
                for part in parts {
                    check(expected, part);
                }
                return;
            }
            let Some(field) = widened_float_field(program, expected, actual) else {
                return;
            };
            report_unstable_struct(diagnostics, value.at, actual, field, rule);
        }
    }
}

fn report_unstable_struct(
    diagnostics: &mut Diagnostics,
    at: Location,
    actual: &Type,
    field: &str,
    rule: &'static str,
) {
    if !diagnostics.as_slice().iter().any(|report| {
        report.primary == at
            && report.code == hgl_diagnostics::Code::Catalogued(codes::KEY_UNSTABLE)
    }) {
        diagnostics.emit(error(
            Category::Type,
            codes::KEY_UNSTABLE,
            at,
            format!("`{actual}` holds an `f64` in `{actual}.{field}` and cannot be used as a key"),
            rule,
        ));
    }
}

/// Find the first field that makes the concrete structure unstable.
fn float_field<'p>(program: &'p Program, ty: &Type) -> Option<&'p str> {
    let Type::Named {
        module,
        declaration,
        kind: NamedKind::Struct,
        ..
    } = ty
    else {
        return None;
    };
    let Detail::Struct(read) = program.modules[*module].details.get(*declaration)? else {
        return None;
    };
    read.members
        .iter()
        .zip(program.field_types(ty)?)
        .find(|(_, ty)| matches!(program.holds_unstable_float(ty), Ok(true)))
        .map(|(member, _)| member.name.as_str())
}

fn has_key_parent(program: &Program, ty: &Type, keys: &[Type]) -> bool {
    let mut found = false;
    parents_above(program, ty, &mut |parent| {
        found = parent.is_some_and(|parent| keys.contains(parent));
        !found
    });
    found
}

fn widened_float_field<'p>(
    program: &'p Program,
    expected: &Type,
    actual: &Type,
) -> Option<&'p str> {
    if expected == actual
        || !matches!(
            expected,
            Type::Named {
                kind: NamedKind::Struct,
                ..
            }
        )
    {
        return None;
    }
    let field = float_field(program, actual)?;
    has_key_parent(program, actual, std::slice::from_ref(expected)).then_some(field)
}

/// TYPE-1 and GEN-39f: a written key can name an abstract type before the
/// concrete applications used by the program have been inferred.
pub(crate) fn warn_unstable_keys(program: &Program, diagnostics: &mut Diagnostics) {
    // Without a struct in any written key, there is no warning site.
    let could_warn = |key: &Type| {
        key.any_part(
            &|part| {
                matches!(
                    part,
                    Type::Named {
                        kind: NamedKind::Struct,
                        ..
                    }
                )
            },
            &|_| false,
        )
    };
    let has_site = program.modules.iter().enumerate().any(|(module, unit)| {
        unit.key_type_inputs
            .iter()
            .any(|input| could_warn(&input.ty))
            || unit.declarations.iter().enumerate().any(|(index, _)| {
                let id = (module, index);
                crate::services::kind_of(program, id) == Some(crate::InterfaceKind::Subscribe)
                    && crate::services::signature_of(program, id)
                        .and_then(crate::services::sent)
                        .is_some_and(|parameter| could_warn(&parameter.ty))
            })
    });
    if !has_site {
        return;
    }
    let descendants = stacker::maybe_grow(128 * 1024, 4 * 1024 * 1024, || {
        unstable_descendants(program)
    });
    if descendants.is_empty() {
        return;
    }
    for (module, unit) in program.modules.iter().enumerate() {
        for input in &unit.key_type_inputs {
            warn_unstable_struct(program, &input.ty, input.at, &descendants, diagnostics);
        }
        for (index, declaration) in unit.declarations.iter().enumerate() {
            let id = (module, index);
            if crate::services::kind_of(program, id) != Some(crate::InterfaceKind::Subscribe) {
                continue;
            }
            let Some(parameter) =
                crate::services::signature_of(program, id).and_then(crate::services::sent)
            else {
                continue;
            };
            let body = program.body_tree.owner(declaration.typing_owner());
            let at = body
                .declaration
                .parameters
                .first()
                .and_then(|binder| binder.annotation)
                .map_or(parameter.at, |ty| {
                    Location::new(declaration.at.file, body.origin(ty.at).span)
                });
            warn_unstable_struct(
                program,
                crate::services::value_type(&parameter.ty),
                at,
                &descendants,
                diagnostics,
            );
        }
    }
}

/// One concrete floating-point witness per applied abstract parent.
fn unstable_descendants(program: &Program) -> HashMap<String, (Type, &str)> {
    let candidates: HashSet<_> = program
        .modules
        .iter()
        .enumerate()
        .flat_map(|(module, unit)| {
            unit.details
                .iter()
                .enumerate()
                .filter_map(move |(index, detail)| {
                    let Detail::Struct(read) = detail else {
                        return None;
                    };
                    let declared = &unit.declarations[index];
                    (!read.parents.is_empty()
                        && !declared.test_only
                        && !program
                            .body_tree
                            .owner(declared.typing_owner())
                            .declaration
                            .abstract_struct)
                        .then_some((module, index))
                })
        })
        .collect();
    if candidates.is_empty() {
        return HashMap::new();
    }

    let mut known = Vec::new();
    let mut seen = HashSet::new();
    let mut applications = AppliedStructs::default();
    let mut collect = |root: &Type| {
        applications.visit(
            program,
            root,
            &mut |ty| {
                if let Type::Named {
                    module,
                    declaration,
                    ..
                } = ty
                    && candidates.contains(&(*module, *declaration))
                    && let Some(identity) = ty.identity()
                    && seen.insert(identity)
                {
                    known.push(ty.clone());
                }
            },
            &mut |read, arguments, widths| {
                program
                    .project_stored(read, arguments, widths, field_and_parent_types(read))
                    .flatten()
                    .collect()
            },
        );
    };
    let mut ordered: Vec<_> = candidates.iter().copied().collect();
    ordered.sort_unstable();
    for (module, index) in ordered {
        let unit = &program.modules[module];
        if let Detail::Struct(read) = &unit.details[index]
            && read.generics.is_empty()
        {
            collect(&Type::Named {
                module,
                declaration: index,
                widths: None,
                name: unit.declarations[index].name.clone(),
                kind: NamedKind::Struct,
                arguments: Vec::new(),
            });
        }
    }
    program_types(program, &mut collect);
    for instance in program.instances().instances() {
        signature_types(instance.signature(), &mut collect);
        body_types(instance.body(), &mut collect);
    }

    let mut descendants = HashMap::new();
    for concrete in known {
        if !matches!(program.holds_unstable_float(&concrete), Ok(true)) {
            continue;
        }
        let Some(field) = float_field(program, &concrete) else {
            continue;
        };
        parents_above(program, &concrete, &mut |parent| {
            if let Some(identity) = parent.and_then(Type::identity) {
                descendants
                    .entry(identity)
                    .or_insert_with(|| (concrete.clone(), field));
            }
            true
        });
    }
    descendants
}

fn warn_unstable_struct(
    program: &Program,
    key: &Type,
    at: Location,
    descendants: &HashMap<String, (Type, &str)>,
    diagnostics: &mut Diagnostics,
) {
    if !matches!(program.holds_unstable_float(key), Ok(false)) {
        return;
    }
    let mut seen = Vec::new();
    let mut pending = vec![(key.clone(), Whole)];
    while let Some((ty, usage)) = pending.pop() {
        if seen.contains(&(ty.clone(), usage)) || seen.len() >= crate::INSTANCES {
            continue;
        }
        if matches!(
            &ty,
            Type::Named {
                kind: NamedKind::Struct,
                ..
            }
        ) {
            if let Some((concrete, field)) = ty.identity().and_then(|id| descendants.get(&id)) {
                diagnostics.defer_warning(
                    Diagnostic::warning(
                        Category::Type,
                        hgl_diagnostics::Code::Catalogued(codes::KEY_UNSTABLE_STRUCT),
                        at,
                        format!(
                            "`{concrete}` holds an `f64` in `{concrete}.{field}` and will fail as a key of type `{key}`"
                        ),
                    )
                    .with_rule("TYPE-1"),
                );
                return;
            }
            if let Some(fields) = program.field_types(&ty) {
                pending.extend(fields.into_iter().map(|field| (field, usage)));
            }
        }
        stored_parts(&ty, usage, |part, used| pending.push((part.clone(), used)));
        seen.push((ty, usage));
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
                diagnostics.emit(storage_limit(at));
            }
            false
        }
    }
}

/// The report at `at` of a type too large to say what it stores (GEN-13).
pub(crate) fn storage_limit(at: Location) -> Diagnostic {
    error(
        Category::Type,
        codes::INSTANCE_LIMIT,
        at,
        format!(
            "checking stored generic types exceeds the compiler's {}-instance or type-size bound",
            crate::INSTANCES
        ),
        "GEN-13",
    )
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

/// Why a type is no set element and no dictionary key.
#[derive(Clone, Copy, PartialEq, Eq)]
enum KeyProblem {
    /// It may be null (TYPE-14).
    Nullable,
    /// It is or holds an `f64` (TYPE-1).
    Unstable,
}

impl KeyProblem {
    /// What is wrong with the key `ty`, which stands where `written` is
    /// written or inferred. A `?` that `written` has itself is reported
    /// where it stands, and not again for each instance.
    fn of(
        program: &Program,
        written: Option<&Type>,
        ty: &Type,
    ) -> Result<Option<Self>, TypeStorageLimit> {
        if matches!(ty, Type::Nullable(_)) && !matches!(written, Some(Type::Nullable(_))) {
            return Ok(Some(Self::Nullable));
        }
        Ok(program.holds_unstable_float(ty)?.then_some(Self::Unstable))
    }

    fn code(self) -> (&'static str, &'static str) {
        match self {
            Self::Nullable => (codes::NULLABLE_KEY, "TYPE-14"),
            Self::Unstable => (codes::KEY_UNSTABLE, "TYPE-1"),
        }
    }

    fn message(self, ty: &Type, dict: bool) -> String {
        match self {
            Self::Nullable if dict => {
                format!("a dictionary's key is never null, and this is `{ty}`")
            }
            Self::Nullable => format!("a set's element is never null, and this is `{ty}`"),
            Self::Unstable => key_message(ty, dict),
        }
    }
}

/// Reports the key `ty` of a type that inference or an instance gives
/// (TYPE-1, TYPE-14). True where it was rejected.
fn reject_key(
    program: &Program,
    (written, ty): (Option<&Type>, &Type),
    (at, dict): (Location, bool),
    diagnostics: &mut Diagnostics,
) -> bool {
    let problem = match KeyProblem::of(program, written, ty) {
        Ok(problem) => problem,
        // Reports the limit.
        Err(_) => {
            holds_or_report(program, ty, at, diagnostics);
            None
        }
    };
    let Some(problem) = problem else {
        return false;
    };
    let (code, rule) = problem.code();
    diagnostics.emit(error(
        Category::Type,
        code,
        at,
        problem.message(ty, dict),
        rule,
    ));
    true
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
            if let Some(fault) = struct_key_fault(program, &written.ty) {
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
/// bodies and inferred key expressions (TYPE-1). Selected branches are
/// checked separately with each pass's bindings (GEN-7j, GEN-17).
pub(crate) fn check_instantiations(
    program: &Program,
    check_branches: impl Fn(
        &Program,
        (usize, usize),
        &[(Location, &Argument)],
        &PackTypes<'_>,
        &mut Diagnostics,
    ) -> Vec<Site>,
    diagnostics: &mut Diagnostics,
) {
    for module in &program.modules {
        for check in &module.instantiation_checks {
            if diagnostics.as_slice().iter().any(|existing| {
                [codes::KEY_UNSTABLE, codes::NULLABLE_KEY]
                    .map(hgl_diagnostics::Code::Catalogued)
                    .contains(&existing.code)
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
            // GEN-8b: no written argument is a named pack's.
            let slots = signature.written_generics();
            let fixed_own: Vec<Location> = slots
                .iter()
                .map(|&slot| &signature.generics[slot])
                .take_while(|generic| !matches!(generic.kind, GenericKind::Pack { .. }))
                .map(|generic| generic.at)
                .collect();
            let fixed_args = &check.arguments[..fixed_own.len().min(check.arguments.len())];
            let (map, type_packs) =
                split_generic_arguments(&signature.generics, &slots, &check.arguments);
            let mut report = Diagnostics::new();
            call_keys(
                program,
                (check.at, &callee.name),
                signature,
                (&fixed_own, fixed_args, &type_packs),
                &[],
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
            let left_out = check_branches(program, check.callee, &map, &packs, &mut body_reports);
            let judged = |key| {
                !(left_out.iter()).any(|&branch| program.body_tree.contains_term(branch, key))
            };
            instance_key_types(
                program,
                check.callee,
                judged,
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
    if let Some(fault) = struct_key_fault(program, ty) {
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
    // GEN-7: a known component can already disqualify the whole key.
    !reject_key(program, (None, key), (at, dict), diagnostics)
        && crate::type_facts::names_parameter(key)
}

/// Checks a call's parameter and result types once its generic arguments and
/// type packs are resolved.
pub(crate) fn call_keys(
    program: &Program,
    (at, callee): (Location, &str),
    signature: &Signature,
    (own, given, type_packs): (&[Location], &[Argument], &[crate::hir::TypePackArgument]),
    arguments: &[crate::hir::Argument],
    diagnostics: &mut Diagnostics,
) {
    if signature.generics.is_empty() {
        return;
    }
    let map: Vec<(Location, &Argument)> = own.iter().copied().zip(given).collect();
    let packs = PackTypes::new(&signature.generics, type_packs);
    let what = format!("this call of `{callee}`");
    for (slot, parameter) in signature.parameters.iter().enumerate() {
        if let Some(fault) = signature_key_fault(program, &parameter.ty, own, (&map, &packs)) {
            if !fault.reported_in_argument(slot, arguments, diagnostics) {
                let place = format!("its parameter `{}`", parameter.name);
                diagnostics.emit(fault.report(at, &what, Some(&place)));
            }
            return;
        }
    }
    if let Some(result) = &signature.result
        && let Some(fault) = signature_key_fault(program, result, own, (&map, &packs))
    {
        diagnostics.emit(fault.report(at, &what, Some("its result")));
    }
}

/// ERR-9, GEN-7: an instance's call check can find a key fault that the
/// source reading already reported inside that call.
pub(crate) fn call_key_already_reported(report: &Diagnostic, diagnostics: &Diagnostics) -> bool {
    if !matches!(
        report.code.as_str(),
        codes::KEY_UNSTABLE | codes::NULLABLE_KEY
    ) || !report.message.starts_with("this call of ")
    {
        return false;
    }
    diagnostics.as_slice().iter().any(|previous| {
        previous.code == report.code
            && previous.primary.file == report.primary.file
            && report.primary.span.start <= previous.primary.span.start
            && previous.primary.span.end <= report.primary.span.end
            && report
                .message
                .strip_suffix(&previous.message)
                .is_some_and(|prefix| prefix.ends_with(": "))
    })
}

/// Generic declarations whose body (or forwarded signature) forms a `set` or
/// `dict` key depending on generic parameters or packs, and the services
/// whose key or request each instance tests (SVC-42).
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
            if crate::services::tests_instances(program, (module, declaration))
                || program.has_inferred_key_exprs((module, declaration))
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
/// `judged` tells the terms judged here: those of a branch that a test of a
/// type selects are [`written_keys`]'s (GEN-7j).
pub(crate) fn instance_key_types(
    program: &Program,
    declaration: (usize, usize),
    judged: impl Fn(TermKey) -> bool,
    project: impl Fn(&Type) -> Option<Type>,
    check_signature: bool,
    diagnostics: &mut Diagnostics,
) {
    let unit = &program.modules[declaration.0];
    let declared = &unit.declarations[declaration.1];
    // SVC-42 item 5: an instance of a service a generic body calls.
    if let Some(report) =
        crate::services::projected_fault(program, declaration, declared.at, &project)
    {
        diagnostics.emit(report);
        return;
    }
    let owner = declared.typing_owner();
    let body = program.body_tree.owner(owner);
    let in_body = |key: TermKey| body.parents.root(key.term()) == Some(Slot::Body);
    let judged = |key| (check_signature || in_body(key)) && judged(key);
    let mut rejected = written_keys(program, owner, judged, &project, diagnostics);
    if let Some(sites) = program.inferred_key_exprs_of(declaration)
        && let Some(Some(body)) = unit.bodies.get(declaration.1)
    {
        let site_set: HashSet<TermKey> = sites.iter().copied().collect();
        walk_statements(&body.statements, &mut |expression| {
            if rejected.contains(&expression.at)
                || !program
                    .term_key_at(owner, expression.at)
                    .is_some_and(|key| site_set.contains(&key))
            {
                return;
            }
            if let Some(projected) = project(&expression.ty) {
                let written = match &expression.ty {
                    Type::Set(key) | Type::Dict { key, .. } => Some(key.as_ref()),
                    _ => None,
                };
                match &projected {
                    Type::Set(key) | Type::Dict { key, .. } => {
                        let dict = matches!(projected, Type::Dict { .. });
                        if reject_key(program, (written, key), (expression.at, dict), diagnostics) {
                            rejected.push(expression.at);
                        }
                    }
                    Type::Named {
                        kind: NamedKind::Struct,
                        ..
                    } => {
                        if let Some(fault) = struct_key_fault(program, &projected) {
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

/// The keys that the types written in `owner` have in an instance, of the
/// terms that `judged` admits: those of `set<E>` and `dict<K, V>`, then those
/// in the fields of the structs applied. Gives where one was reported.
pub(crate) fn written_keys(
    program: &Program,
    owner: OwnerId,
    judged: impl Fn(TermKey) -> bool,
    project: impl Fn(&Type) -> Option<Type>,
    diagnostics: &mut Diagnostics,
) -> Vec<Location> {
    let store = &program.body_tree;
    let mut rejected: Vec<Location> = Vec::new();
    // #1649: a rejected input inside this one, by owner and preorder.
    let mut rejected_inputs: Vec<TermKey> = Vec::new();

    let mut inputs: Vec<&KeyTypeInput> = owner_key_inputs(program, owner)
        .filter(|input| judged(input.key))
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
            && reject_key(
                program,
                (Some(&input.ty), &projected),
                (input.at, input.dict),
                diagnostics,
            )
        {
            rejected.push(input.at);
            rejected_inputs.push(input.key);
        }
    }

    for (key, written) in owner_struct_applications(program, owner) {
        if rejected.contains(&written.at) || !names_a_parameter(&written.ty) || !judged(*key) {
            continue;
        }
        if let Some(projected) = project(&written.ty)
            && let Some(fault) = struct_key_fault(program, &projected)
        {
            rejected.push(written.at);
            diagnostics.emit(fault.report(written.at, &format!("`{projected}`"), None));
        }
    }
    rejected
}

fn declaration_key_inputs(
    program: &Program,
    (module, declaration): (usize, usize),
) -> impl Iterator<Item = &KeyTypeInput> {
    let declared = &program.modules[module].declarations[declaration];
    owner_key_inputs(program, declared.typing_owner())
}

/// The `set` and `dict` keys written in `owner`.
fn owner_key_inputs(program: &Program, owner: OwnerId) -> impl Iterator<Item = &KeyTypeInput> {
    program
        .module_of(owner)
        .into_iter()
        .flat_map(|unit| &unit.key_type_inputs)
        .filter(move |input| input.key.owner() == owner)
}

fn declaration_struct_applications(
    program: &Program,
    (module, declaration): (usize, usize),
) -> impl Iterator<Item = &(TermKey, WrittenType)> {
    let declared = &program.modules[module].declarations[declaration];
    owner_struct_applications(program, declared.typing_owner())
}

/// The struct applications written in `owner`.
fn owner_struct_applications(
    program: &Program,
    owner: OwnerId,
) -> impl Iterator<Item = &(TermKey, WrittenType)> {
    program
        .module_of(owner)
        .into_iter()
        .flat_map(|unit| &unit.struct_applications)
        .filter(move |(key, _)| key.owner() == owner)
}

enum KeyFault {
    Limit,
    Invalid {
        path: Vec<String>,
        holder: String,
        detail: String,
        problem: KeyProblem,
    },
}

impl KeyFault {
    /// ERR-9: a literal can establish the same invalid key before selection.
    fn reported_in_argument(
        &self,
        slot: usize,
        arguments: &[crate::hir::Argument],
        diagnostics: &Diagnostics,
    ) -> bool {
        let Self::Invalid {
            detail, problem, ..
        } = self
        else {
            return false;
        };
        let (code, _) = problem.code();
        arguments
            .iter()
            .filter(|argument| argument.parameter == Some(slot))
            .any(|argument| {
                let at = argument.value.at;
                diagnostics.as_slice().iter().any(|report| {
                    report.code.as_str() == code
                        && report.message == *detail
                        && report.primary.file == at.file
                        && at.span.start <= report.primary.span.start
                        && report.primary.span.end <= at.span.end
                })
            })
    }

    fn report(&self, at: Location, what: &str, place: Option<&str>) -> Diagnostic {
        let Self::Invalid {
            path,
            holder,
            detail,
            problem,
        } = self
        else {
            return storage_limit(at);
        };
        let field = (!path.is_empty()).then(|| format!("`{}`", path.join(".")));
        let place = match (place, field) {
            (Some(place), Some(field)) => format!("{place}'s field {field}"),
            (Some(place), None) => place.to_string(),
            (None, Some(field)) => field,
            (None, None) => "a type".to_string(),
        };
        let (code, rule) = problem.code();
        error(
            Category::Type,
            code,
            at,
            format!("{what} makes {place} a `{holder}`: {detail}"),
            rule,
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

fn depends_on_own(ty: &Type, own: &[Location]) -> bool {
    names_one_of(ty, own)
        || ty.any_part(&|part| matches!(part, Type::PackMember { .. }), &|_| false)
}

/// The types `arguments` give the pack at `slot`; `None` where one is none.
pub(crate) fn type_pack_argument(
    slot: usize,
    arguments: &[Argument],
) -> Option<crate::hir::TypePackArgument> {
    let types: Option<Vec<Type>> = arguments
        .iter()
        .map(|argument| match argument {
            Argument::Type(ty) => Some(ty.clone()),
            _ => None,
        })
        .collect();
    Some(crate::hir::TypePackArgument::positional(slot, types?))
}

/// The types an application's `arguments` give each type pack of the struct
/// (GEN-10c).
pub(crate) fn struct_packs(
    read: &StructType,
    arguments: &[Argument],
) -> Vec<crate::hir::TypePackArgument> {
    applied_packs(read, arguments, None)
}

/// The packs of an inferred struct whose flat arguments alone lose the split.
pub(crate) fn retained_packs(
    program: &Program,
    (module, declaration): (usize, usize),
    arguments: &[Argument],
    widths: Option<&[usize]>,
) -> Vec<crate::hir::TypePackArgument> {
    construction_packs(program, (module, declaration), arguments, widths, false)
}

/// GEN-10d: an inferred construction knows the split even when every
/// later pack has one type and the type itself needs no stored widths.
/// A written application still goes through the ordinary spread checks.
pub(crate) fn construction_packs(
    program: &Program,
    (module, declaration): (usize, usize),
    arguments: &[Argument],
    widths: Option<&[usize]>,
    inferred: bool,
) -> Vec<crate::hir::TypePackArgument> {
    let Detail::Struct(read) = &program.modules[module].details[declaration] else {
        return Vec::new();
    };
    let mut packs = read
        .generics
        .iter()
        .filter(|p| matches!(p.kind, GenericKind::Pack { .. }));
    if widths.is_some() || inferred && packs.nth(1).is_some() {
        applied_packs(read, arguments, widths)
    } else {
        Vec::new()
    }
}

/// GEN-10d: each pack gets its own range, including an empty one.
pub(crate) fn applied_packs(
    read: &StructType,
    arguments: &[Argument],
    widths: Option<&[usize]>,
) -> Vec<crate::hir::TypePackArgument> {
    read.generics
        .iter()
        .enumerate()
        .filter(|(_, generic)| matches!(generic.kind, GenericKind::Pack { .. }))
        .filter_map(|(slot, _)| type_pack_argument(slot, read.taken_in(slot, arguments, widths)))
        .collect()
}

/// The arguments a callable's `instantiate` writes, split at its pack.
/// `slots` is the place of the parameter each argument can be given to.
pub(crate) fn split_generic_arguments<'a>(
    generics: &[crate::types::GenericParameter],
    slots: &[usize],
    arguments: &'a [Argument],
) -> (
    Vec<(Location, &'a Argument)>,
    Vec<crate::hir::TypePackArgument>,
) {
    let fixed_count = slots
        .iter()
        .position(|&slot| matches!(generics[slot].kind, GenericKind::Pack { .. }))
        .unwrap_or(slots.len());
    let map: Vec<(Location, &Argument)> = slots[..fixed_count]
        .iter()
        .map(|&slot| generics[slot].at)
        .zip(arguments)
        .collect();
    let type_packs = if let Some(&pack) = slots.get(fixed_count)
        && arguments.len() >= fixed_count
    {
        type_pack_argument(pack, &arguments[fixed_count..])
            .into_iter()
            .collect()
    } else {
        Vec::new()
    };
    (map, type_packs)
}

type AppliedKey = (String, Option<crate::types::StructWidths>);

/// Each application needs checking once, even if some arguments are still
/// symbolic. A different argument can already decide a key (TYPE-1, TYPE-14).
#[derive(Default)]
struct KeyWalk {
    seen: HashMap<(usize, usize), HashSet<AppliedKey>>,
    path: Vec<((usize, usize), String)>,
}

fn struct_key_fault(program: &Program, application: &Type) -> Option<KeyFault> {
    KeyWalk::default().application(program, application)
}

fn signature_key_fault(
    program: &Program,
    declared: &Type,
    own: &[Location],
    (map, packs): (&[(Location, &Argument)], &PackTypes<'_>),
) -> Option<KeyFault> {
    KeyWalk::default().in_type(program, declared, (map, packs, own))
}

fn project_type(ty: &Type, map: &[(Location, &Argument)], packs: &PackTypes<'_>) -> Type {
    packs
        .project(ty, map)
        .unwrap_or_else(|_| substitute_within(ty, map))
}

impl KeyWalk {
    fn application(&mut self, program: &Program, application: &Type) -> Option<KeyFault> {
        let Type::Named {
            module,
            declaration,
            arguments,
            widths,
            kind: NamedKind::Struct,
            ..
        } = application
        else {
            return None;
        };
        let id = (*module, *declaration);
        let Some(Detail::Struct(read)) = program.modules.get(*module)?.details.get(*declaration)
        else {
            return None;
        };
        // GEN-13d bounds instances per declaration. Count a repeated
        // application once, including a recursive return to the root.
        if let Some(key) = crate::instance_set::bounded_instance_key(id, arguments, &[], &[]) {
            let instances = self.seen.entry(id).or_default();
            if !instances.insert((key, widths.clone())) {
                return None;
            }
            if instances.len() > crate::INSTANCES {
                return Some(KeyFault::Limit);
            }
        } else if !self.path.is_empty() {
            // The root can be read as written. Bound the applications
            // produced by expanding fields.
            return Some(KeyFault::Limit);
        }
        let own: Vec<Location> = read.generics.iter().map(|generic| generic.at).collect();
        let map = read.single_arguments_in(arguments, widths.as_deref());
        let packs_vec = applied_packs(read, arguments, widths.as_deref());
        let packs = PackTypes::new(&read.generics, &packs_vec);
        // A chain of distinct structs can be arbitrarily deep. Give the
        // field walk more stack on demand, as in ordinary::fields.
        stacker::maybe_grow(128 * 1024, 4 * 1024 * 1024, || {
            read.members.iter().find_map(|member| {
                self.path.push((id, member.name.clone()));
                let fault = self.in_type(program, &member.ty, (&map, &packs, &own));
                self.path.pop();
                fault
            })
        })
    }

    fn in_type(
        &mut self,
        program: &Program,
        declared: &Type,
        (map, packs, own): (&[(Location, &Argument)], &PackTypes<'_>, &[Location]),
    ) -> Option<KeyFault> {
        match declared {
            Type::Set(key) | Type::Dict { key, .. } if depends_on_own(key, own) => {
                let projected = project_type(key, map, packs);
                match KeyProblem::of(program, Some(key), &projected) {
                    Err(_) => return Some(KeyFault::Limit),
                    Ok(Some(problem)) => {
                        let (holder, dict) = match declared {
                            Type::Dict { value, .. } => {
                                let value = project_type(value, map, packs);
                                (format!("dict<{projected}, {value}>"), true)
                            }
                            _ => (format!("set<{projected}>"), false),
                        };
                        return Some(KeyFault::Invalid {
                            path: self.path.iter().map(|(_, name)| name.clone()).collect(),
                            holder,
                            detail: problem.message(&projected, dict),
                            problem,
                        });
                    }
                    Ok(None) => {}
                }
            }
            Type::Named {
                module,
                declaration,
                kind: NamedKind::Struct,
                ..
            } if depends_on_own(declared, own) => {
                if let Some(found) = parts(declared)
                    .into_iter()
                    .find_map(|part| self.in_type(program, part, (map, packs, own)))
                {
                    return Some(found);
                }
                // TYPE-6 has already rejected a cycle that builds an argument
                // from a parameter. A permutation of whole parameters is legal.
                let id = (*module, *declaration);
                if self.path.iter().any(|(parent, _)| *parent == id)
                    && crate::declared::grown(declared, own, &|next| next == id).is_some()
                {
                    return None;
                }
                let application = project_type(declared, map, packs);
                return self.application(program, &application);
            }
            _ => {}
        }
        parts(declared)
            .into_iter()
            .find_map(|part| self.in_type(program, part, (map, packs, own)))
    }
}
