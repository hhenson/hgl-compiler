//! Static operand types for `Type` constants read outside a body and
//! declaration-level deferred `type(...)` generic arguments (TYPE-18, GEN-13),
//! and the operand of a `type(e)` a body holds, read cold.
//!
//! The ordinary expression reader checks the operand; its HIR and effects
//! are discarded, so no second expression semantics is maintained here.

use crate::body::terms::Operand;
use crate::body::{OwnerId, Site};
use crate::substitution::{Specialization, TypePart, for_each_part};
use crate::values::SourceUse;
use crate::values::operands::SourceOperands;
use crate::values::written::OperandUses;
use easy_ext::ext;
use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};

use hgl_diagnostics::{Diagnostic, Diagnostics, Location, Severity};
use hgl_source::{FileId, Span};

use super::pack_lengths::states_a_member;
use super::{Typer, tables};
use crate::constant::{
    Constants, Fault, NoDefault, QueryType, Refused, Repeated, Scope, Typed,
    has_deferred_type_query, type_has_deferred_query,
};
use crate::declared::{substitute_within, symbolic_argument};
use crate::hir::LocalId;
use crate::program::{Binding, LocalKind, Served};
use crate::types::{Argument, Constant, ConstantValue, GenericKind, StructType};
use crate::{Declaration, Detail, Program, Scalar, Signature, Type};

/// The enclosing reader supplies the type visible under its declaration bounds.
pub(super) type CapturedLocalType =
    for<'read, 'env> fn(&'read Typer<'env>, LocalId) -> Cow<'read, Type>;

/// The enclosing reader reports a comparison-induced repeated set member or
/// dictionary key in a deferred generic argument (EXPR-9, GEN-8).
pub(super) type ReportRepeatedArgument = for<'typer, 'env, 'node, 'text, 'place> fn(
    &'typer mut Typer<'env>,
    super::Written<'node>,
    &'text str,
    &'place str,
    Location,
) -> bool;

/// True where `node` holds a `type(...)` query (TYPE-18).
pub(super) fn holds_type_query(node: &SourceUse) -> bool {
    let mut queries = Vec::new();
    outermost_type_queries(node, &mut queries);
    !queries.is_empty()
}

/// Collects every outermost `type(...)` query inside `node` (queries nested
/// inside another `type(...)` are typed as part of the outer operand).
pub(crate) fn outermost_type_queries(node: &SourceUse, found: &mut Vec<SourceUse>) {
    node.visit(|node| {
        if matches!(
            node.term(),
            crate::body::Term::Apply {
                head: crate::body::terms::Head::Primitive(crate::body::terms::Primitive::TypeQuery),
                ..
            }
        ) {
            found.push(node.ungrouped());
            return false;
        }
        true
    });
}

/// TYPE-18: a cold query supplied by the constant reader.
pub(crate) fn query_type_of(
    program: &Program,
    file: FileId,
    (owner, used): (crate::body::OwnerId, crate::body::Use),
) -> QueryType {
    let query = program.operand_use(owner, used);
    if !query.store.origin(query.site()).is_written() {
        return QueryType::Unresolved;
    }
    query_type(program, file, &query.retain())
}

/// Read a query in its declaration's lexical environment without emitting
/// diagnostics. Used when `crate::constant` evaluates a module constant
/// whose expression contains `type(...)` (TYPE-18).
pub(crate) fn query_type(program: &Program, file: FileId, query: &SourceUse) -> QueryType {
    query_type_with_bindings(program, file, query, &[], true, None)
}

/// Read a cold `type(e)` query in its declaration's lexical environment.
///
/// When `sink` is `Some`, operand diagnostics are emitted into it so ill-typed
/// operands retain their own errors rather than collapsing into a generic
/// constant diagnostic (TYPE-18, ERR-9).
pub(crate) fn query_type_into(
    program: &Program,
    file: FileId,
    query: &SourceUse,
    sink: Option<&mut Diagnostics>,
) -> QueryType {
    query_type_with_bindings(program, file, query, &[], false, sink)
}

fn query_type_with_bindings(
    program: &Program,
    file: FileId,
    query: &SourceUse,
    instance: &[(Location, Argument)],
    declaration_pass: bool,
    sink: Option<&mut Diagnostics>,
) -> QueryType {
    // A constant or generic-argument cycle cannot resolve a `type(...)` query
    // by re-entering the same query node.
    thread_local! {
        static READING: RefCell<Vec<Location>> = const { RefCell::new(Vec::new()) };
    }
    let at = Location::new(file, query.span());
    let already_reading = READING.with(|reading| {
        if reading.borrow().contains(&at) {
            return true;
        }
        reading.borrow_mut().push(at);
        false
    });
    if already_reading {
        return QueryType::Unresolved;
    }
    let result =
        query_type_with_bindings_inner(program, file, query, instance, declaration_pass, sink);
    READING.with(|reading| {
        reading.borrow_mut().pop();
    });
    result
}

/// TYPE-18: a query outside a declaration uses a test or instantiate owner.
fn query_stand_in(
    program: &Program,
    module: &crate::program::Module,
    file: FileId,
    query: &SourceUse,
) -> Option<Declaration> {
    let file_index = module.files.iter().position(|source| source.file == file)?;
    let owner = module
        .instantiations
        .iter()
        .any(|&(_, owner)| owner == query.owner)
        .then_some(query.owner);
    let span = owner.map_or_else(|| query.span(), |item| program.body_tree.owner(item).span());
    Some(Declaration::stand_in(
        "type query",
        Location::new(file, query.span()),
        file_index,
        span,
        owner,
        false,
    ))
}

/// TYPE-18: borrow a callable signature or build the query's local one.
fn query_signature(detail: Option<&Detail>) -> Cow<'_, Signature> {
    match detail {
        Some(Detail::Callable(signature)) => Cow::Borrowed(signature),
        Some(Detail::Struct(read)) => Cow::Owned(Signature::of_struct(read)),
        _ => Cow::Owned(Signature {
            generics: Vec::new(),
            parameters: Vec::new(),
            result: None,
            reference: false,
        }),
    }
}

fn query_type_with_bindings_inner(
    program: &Program,
    file: FileId,
    query: &SourceUse,
    instance: &[(Location, Argument)],
    declaration_pass: bool,
    sink: Option<&mut Diagnostics>,
) -> QueryType {
    let Some(module) = program.module_of(query.owner) else {
        return QueryType::Unresolved;
    };
    let found = module
        .declarations
        .iter()
        .enumerate()
        .find(|(_, declaration)| declaration.owner == Some(query.owner));
    // TYPE-18: a test has no declaration. An instantiate item supplies
    // its own owner for lookup, just as in its ordinary check (#1469).
    let stand_in;
    let declaration = if let Some((_, declaration)) = found {
        declaration
    } else {
        let Some(synthetic) = query_stand_in(program, module, file, query) else {
            return QueryType::Unresolved;
        };
        stand_in = synthetic;
        &stand_in
    };
    let signature = query_signature(found.and_then(|(position, _)| module.details.get(position)));
    let signature = signature.as_ref();
    let map: Vec<_> = instance.iter().map(|(at, arg)| (*at, arg)).collect();
    let captured: HashMap<Location, &Argument> = map.iter().copied().collect();
    // TYPE-18, GEN-7: a replay marker or a captured local binds a local or
    // the query, never a generic a written type can name. Only the
    // generics' bindings specialize the operand's types (#1895).
    let generics: HashSet<Location> = signature.generics.iter().map(|g| g.at).collect();
    let generic_map: Vec<_> = map
        .iter()
        .copied()
        .filter(|(at, _)| generics.contains(at))
        .collect();
    // GEN-7 D2, I3: a replayed initializer's written types and generic
    // arguments see the instance's arguments, as the query's own do.
    let index = if instance
        .iter()
        .any(|(_, argument)| matches!(argument, Argument::NoResult))
    {
        initializers(query.body())
    } else {
        HashMap::new()
    };
    let replays: Vec<_> = instance
        .iter()
        .filter(|(_, argument)| matches!(argument, Argument::NoResult))
        .filter_map(|(at, _)| index.get(&at.span))
        .map(|&value| query.to(value))
        .collect();
    let roots: Vec<_> = std::iter::once(query.view())
        .chain(replays.iter().map(SourceUse::view))
        .collect();
    tables::project_operand(
        module,
        &roots,
        !map.is_empty(),
        |argument| crate::instance::placed(argument, &generic_map),
        |ty| program.specialize_type(ty, &generic_map),
        |found| {
            let mut discard = Diagnostics::new();
            let diagnostics = sink.unwrap_or(&mut discard);
            let before = diagnostics.len();
            // Skip lexical prechecks so a TYPE-18 query in a requirement or
            // declaration header cannot recurse back into query_type_into.
            // TYPE-18: even in a named test the query retains its own scope.
            let query_root = declaration.owner.is_none().then(|| query.site());
            let env = super::Env {
                query_root,
                inputs: super::InstanceInputs {
                    arguments: Some(instance.iter().cloned().collect()),
                    ..Default::default()
                },
                ..super::Env::new(program, module, declaration, signature, found)
            };
            let mut typer = Typer::from_env(env, found.selecting, diagnostics);
            for parameter in &signature.parameters {
                // ERR-12: a guarded parameter's captured type is already
                // specialized and more precise than its signature.
                let ty = match captured.get(&parameter.at) {
                    Some(Argument::Type(ty)) => ty.clone(),
                    _ if parameter.pack.is_some() => Type::Unknown,
                    _ => program.specialize_type(&parameter.ty, &generic_map),
                };
                let kind = if parameter.var {
                    LocalKind::Var
                } else {
                    LocalKind::Parameter
                };
                typer.declare(&parameter.name, parameter.at, kind, ty, true);
            }
            if !instance.is_empty() {
                typer.declare_query_locals(query, instance, &index);
            }
            let Some(operand) = query.operand(crate::body::terms::Operand::Sole) else {
                return QueryType::Unresolved;
            };
            let mut ty = typer.in_type_query(|typer| {
                let first = typer.flow.locals().len();
                let value = typer.read_source(&operand, None);
                typer.keep_query_facts(query, &value, first);
                value.ty
            });
            if !map.is_empty() {
                // A nested constructor can keep ordinary value expressions such as
                // N*2+1 in its nominal arguments. The enclosing Type describes the
                // concrete application after those arguments have also been placed.
                ty = program.specialize_type(&ty, &generic_map);
            }
            let new_errors = typer.results.diagnostics.as_slice()[before..]
                .iter()
                .any(|report| report.severity == Severity::Error);
            let has_unknown = ty
                .any_part(&|part| matches!(part, Type::Unknown | Type::Hole), &|_| {
                    false
                });
            if new_errors {
                QueryType::Reported
            // A selected generic fallback can already have a definite result, yet
            // a more-specific overload can replace it when the instance is made.
            } else if declaration_pass
                && !signature.generics.is_empty()
                && !type_has_deferred_query(&ty)
                && (!found.selecting.borrow().is_empty() || typer.results.nested_query_selects())
            {
                // A declaration query starts with fresh locals and no enclosing guard.
                QueryType::InstanceDependent(typer.query_bindings(query, |typer, local| {
                    Cow::Borrowed(&typer.flow.locals()[local].ty)
                }))
            } else if has_unknown || type_has_deferred_query(&ty) {
                QueryType::Unresolved
            } else {
                QueryType::Resolved(ty)
            }
        },
    )
}

/// Capture a generic parameter until a cold operand selects its concrete result.
fn query_binding(g: &crate::GenericParameter) -> (Location, Argument) {
    (g.at, symbolic_argument(g))
}

/// TYPE-18, GEN-7: mark a provisional local for replay. A local is
/// otherwise bound to its type; binding it to no result says its type
/// is its initializer's where the query is read.
fn replayed(at: Location) -> (Location, Argument) {
    (at, Argument::NoResult)
}

/// TYPE-18, GEN-7, ERR-12: mark a capture that only the instance's reread
/// can settle. The query itself, bound to no result, says that the capture
/// left out a type a trial needs, such as a guarded parameter's.
fn waits(query: Location) -> (Location, Argument) {
    (query, Argument::NoResult)
}

/// True where [`waits`] marked the capture of the query at `at`.
fn only_in_instance(at: Location, bindings: &[(Location, Argument)]) -> bool {
    bindings.contains(&waits(at))
}

/// The initializers of the locals declared in `body` without a written
/// type, whose type is the initializer's (EXPR-3), by the span of the
/// name. One walk of the owner serves a whole capture or replay.
fn initializers(body: &crate::body::OwnerBody) -> HashMap<Span, crate::body::Use> {
    use crate::body::{Term, walk};
    #[cfg(test)]
    INITIALIZER_WALKS.set(INITIALIZER_WALKS.get() + 1);
    walk::reached(body, walk::roots(body))
        .into_iter()
        .filter_map(|reached| match body.term(reached.term) {
            Term::Bind { binder } if binder.annotation.is_none() => {
                Some((binder.name.as_ref()?.span, binder.default?))
            }
            _ => None,
        })
        .collect()
}

#[cfg(test)]
thread_local! {
    /// Walks of an owner for its initializers ([`initializers`]).
    pub(crate) static INITIALIZER_WALKS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    /// Initializers read for a replayed local.
    pub(crate) static REPLAYS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    /// Parameter locations a capture indexes or looks a local up in.
    pub(crate) static PARAMETER_PROBES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Resolves declaration-level `ConstantValue::DeferredTypeQuery` entries left
/// by `read::complete` once all modules' signatures and initial struct members are
/// populated (TYPE-18, GEN-13).
///
/// Body-level, test-level, and default/constant-initializer deferred queries
/// are left intact so `values::check` resolves them with body locals in scope
/// and `reread_instance_body` can specialize them per generic instance.
///
/// Returns `true` if any `Detail::Struct` changed (requiring struct parents
/// and members to be recomputed before field-conflict and recursion checks).
pub(crate) fn resolve_declared_type_queries(
    program: &mut Program,
    diagnostics: &mut Diagnostics,
) -> bool {
    let mut any_struct_changed =
        crate::read::normalize_read_pack_members(program, Some(states_a_member));
    if !has_any_declared_deferred(program) {
        return any_struct_changed;
    }
    // Each update replaces a deferred query with a resolved constant. A chain
    // may cross any number of declarations; a cycle makes no further progress.
    loop {
        let mut pass = QueryPass::default();
        let (updates, struct_changed) = resolve_pass(program, None, &mut pass);
        program.has_dependent_type_queries |= pass.instance_dependent;
        if !pass.resolved || updates.is_empty() {
            break;
        }
        apply_updates(program, updates);
        if struct_changed {
            any_struct_changed = true;
            crate::declared::refresh_members(program);
        }
    }
    if has_any_declared_deferred(program) {
        let mut pass = QueryPass::default();
        let (updates, struct_changed) = resolve_pass(program, Some(diagnostics), &mut pass);
        program.has_dependent_type_queries |= pass.instance_dependent;
        if !updates.is_empty() {
            apply_updates(program, updates);
            if struct_changed {
                any_struct_changed = true;
                crate::declared::refresh_members(program);
            }
        }
    }
    any_struct_changed
}

/// OPS-2, UNIT-13: works out each `==` of two struct constants that an argument
/// of a type holds, `F<(A == B)>`, wherever the type is written, once the
/// fields of every struct are read. Returns `true` where a struct changed, as
/// [`resolve_declared_type_queries`] does.
pub(crate) fn settle_declared_comparisons(program: &mut Program) -> bool {
    // OPS-12: no declaration changes until the updates are applied, so one
    // selection serves each comparison of a type here.
    program.comparisons.settle();
    let (mut updates, struct_changed) = changed_slots(program, &mut |module, place, ty| {
        settled_comparisons(program, ty, || match place {
            SlotPlace::Declaration(position) => {
                let test = module.declarations[position].test_only;
                crate::TestCandidateScope::of(program, module, test)
            }
            SlotPlace::Written(key) => owner_view(program, module, key.owner()),
        })
    });
    for (index, module) in program.modules.iter().enumerate() {
        settle_applied_types(program, (index, module), &mut updates);
    }
    program.comparisons.forget();
    apply_updates(program, updates);
    struct_changed
}

/// The part of [`settle_declared_comparisons`] that [`changed_slots`] does not
/// visit: the type arguments of calls (GEN-8), the generic arguments of each
/// `instantiate` and of each `serves` (SVC-35), the types of collection keys
/// (TYPE-25) and each struct with its arguments (GEN-3). A value argument of a
/// call, `flag<(A == B)>()`, is worked out where the call is read.
fn settle_applied_types(
    program: &Program,
    (index, module): (usize, &crate::Module),
    updates: &mut Vec<SlotUpdate>,
) {
    let written = |owner: OwnerId, ty: &Type| {
        settled_comparisons(program, ty, || owner_view(program, module, owner))
    };
    let given = |owner: OwnerId, argument: &Argument| {
        settled_argument(program, argument, || owner_view(program, module, owner))
    };
    for (slot, (key, call)) in module.applications().enumerate() {
        for (position, (_, argument)) in call.arguments.iter().enumerate() {
            let Argument::Type(ty) = argument else {
                continue;
            };
            let next = written(key.owner(), ty).map(Argument::Type);
            updates.extend(next.map(|next| SlotUpdate::Application(index, slot, position, next)));
        }
    }
    for (slot, check) in module.instantiation_checks.iter().enumerate() {
        for (position, argument) in check.arguments.iter().enumerate() {
            let next = given(check.owner, argument);
            updates.extend(next.map(|next| SlotUpdate::Instantiation(index, slot, position, next)));
        }
    }
    for (declaration, all) in module.served.iter().enumerate() {
        for (slot, served) in all.iter().enumerate() {
            for (position, (_, argument)) in served.arguments.iter().enumerate() {
                let next = settled_argument(program, argument, || {
                    let test = module.declarations[declaration].test_only;
                    crate::TestCandidateScope::of(program, module, test)
                });
                let place = (declaration, slot, position);
                updates.extend(next.map(|next| SlotUpdate::Served(index, place, next)));
            }
        }
    }
    for (slot, input) in module.key_type_inputs.iter().enumerate() {
        let next = written(input.key.owner(), &input.ty);
        updates.extend(next.map(|ty| SlotUpdate::KeyType(index, slot, ty)));
    }
    for (slot, (key, applied)) in module.struct_applications.iter().enumerate() {
        let next = written(key.owner(), &applied.ty);
        updates.extend(next.map(|ty| SlotUpdate::StructApplication(index, slot, ty)));
    }
}

/// TST-1, UNIT-14: the candidates that what `owner` writes in `module` sees.
/// An `instantiate`, a `run` or a `store` belongs to no declaration and is no
/// test's. A `bind` is one's where a test holds it (SVC-11).
pub(super) fn owner_view(
    program: &Program,
    module: &crate::Module,
    owner: OwnerId,
) -> Option<crate::TestCandidateScope> {
    let declared = (module.declarations.iter()).find(|declared| declared.owner == Some(owner));
    let test = match declared {
        Some(declared) => declared.test_only,
        None => {
            module.tests.iter().any(|test| test.owner == owner)
                || (module.binds.iter()).any(|bind| bind.owner == owner && bind.test.is_some())
        }
    };
    crate::TestCandidateScope::of(program, module, test)
}

/// `ty` with the comparisons in it worked out, by the candidates that `view`
/// gives. `None` where none is. `view` is asked only where `ty` holds one.
fn settled_comparisons(
    program: &Program,
    ty: &Type,
    view: impl FnOnce() -> Option<crate::TestCandidateScope>,
) -> Option<Type> {
    fn settle(program: &Program, constants: &Constants, ty: &mut Type) -> bool {
        let mut changed = false;
        for_each_part(ty, &mut |part| match part {
            TypePart::Type(ty) | TypePart::Key(ty) => changed |= settle(program, constants, ty),
            TypePart::Constant(constant) => {
                let value = &constant.value;
                if let Some(value) = crate::constant::settled_comparison(value, program, constants)
                {
                    constant.value = value;
                    changed = true;
                }
            }
        });
        changed
    }
    if !ty.any_part(&|_| false, &|constant| {
        crate::constant::holds_comparison(&constant.value)
    }) {
        return None;
    }
    let constants = Constants::default();
    constants.see(view());
    let mut settled = ty.clone();
    settle(program, &constants, &mut settled).then_some(settled)
}

/// [`settled_comparisons`] for a generic argument, a type or a value.
fn settled_argument(
    program: &Program,
    argument: &Argument,
    view: impl FnOnce() -> Option<crate::TestCandidateScope>,
) -> Option<Argument> {
    match argument {
        Argument::Type(ty) => settled_comparisons(program, ty, view).map(Argument::Type),
        Argument::Constant(constant) if crate::constant::holds_comparison(&constant.value) => {
            let constants = Constants::default();
            constants.see(view());
            let value = crate::constant::settled_comparison(&constant.value, program, &constants)?;
            Some(Argument::Constant(Constant {
                text: constant.text.clone(),
                value,
            }))
        }
        Argument::Constant(_) | Argument::NoResult => None,
    }
}

/// Reads the generic arguments each `serves` writes once what they are
/// read with is known: the type queries in them (TYPE-18, GEN-8), and
/// the type its place gives a constant written for a parameter that
/// declares none (SVC-35 item 1, GEN-13b). Nothing a declaration is read
/// with depends on one, so a single pass, after the declarations' own
/// queries, is enough.
pub(crate) fn settle_served_arguments(program: &mut Program, diagnostics: &mut Diagnostics) {
    let mut settled = Vec::new();
    for (module, unit) in program.modules.iter().enumerate() {
        for (declaration, all) in unit.served.iter().enumerate() {
            for (index, served) in all.iter().enumerate() {
                if let Some(served) = settled_served(program, served, diagnostics) {
                    settled.push((module, declaration, index, served));
                }
            }
        }
    }
    for (module, declaration, index, served) in settled {
        program.modules[module].served[declaration][index] = served;
    }
}

/// `served` with its arguments read again; `None` where none is.
fn settled_served(
    program: &Program,
    served: &Served,
    diagnostics: &mut Diagnostics,
) -> Option<Served> {
    let (module, declaration) = served.interface?;
    let Some(Detail::Callable(signature)) = program.modules[module].details.get(declaration) else {
        return None;
    };
    let mut settled = served.clone();
    // What a written type holds was reported where it was read as one of
    // the declaration's, and is not reported again (ERR-9).
    let mut found = Diagnostics::new();
    for (place, (at, argument)) in served.arguments.iter().enumerate() {
        let next = match argument {
            Argument::Type(ty) if type_has_deferred_query(ty) => Argument::Type(
                resolve_type_declared(program, ty, Some(&mut found), &mut QueryPass::default()),
            ),
            Argument::Constant(constant) => {
                let generic = signature.generics.get(place);
                // An argument before this one may say its type, and is
                // read by now.
                let expected = crate::services::served_value_type(program, &settled, place)
                    .filter(|ty| !ty.is_untold() && !crate::declared::names_parameter(ty));
                let deferred = has_deferred_type_query(&constant.value);
                // One whose parameter writes a type was held to it as it
                // was read, and the adaptor's own parameter is
                // `services::check`'s to compare.
                let untyped = expected.is_some()
                    && generic.is_some_and(|generic| {
                        matches!(generic.kind, GenericKind::Value(Type::Unknown | Type::Hole))
                    })
                    && !matches!(
                        constant.value,
                        ConstantValue::Unknown | ConstantValue::Parameter { .. }
                    );
                if !deferred && !untyped {
                    continue;
                }
                let name =
                    generic.map(|generic| format!("`{}` of `{}`", generic.name, served.name));
                Argument::Constant(Constant {
                    text: constant.text.clone(),
                    value: evaluate_deferred_declared(
                        program,
                        (*at, None),
                        expected.as_ref(),
                        name.as_deref(),
                        Some(&mut found),
                        &mut QueryPass::default(),
                    ),
                })
            }
            _ => continue,
        };
        settled.arguments[place].1 = next;
    }
    diagnostics.extend(found.as_slice().iter().cloned());
    (settled != *served).then_some(settled)
}

/// Identifies a slot with a type or a generic argument to update after a pass.
enum SlotUpdate {
    Constant(usize, usize, Type),
    StructGeneric(usize, usize, usize, Type),
    StructParent(usize, usize, usize, Type),
    StructField(usize, usize, usize, Type),
    NativeProperty(usize, usize, usize, Type),
    CallableGeneric(usize, usize, usize, Type),
    CallableParam(usize, usize, usize, Type),
    CallableResult(usize, usize, Type),
    Written(usize, usize, Type),
    DeltaInput(usize, usize, Type),
    KeyType(usize, usize, Type),
    StructApplication(usize, usize, Type),
    /// The argument at a position of the call in this slot.
    Application(usize, usize, usize, Argument),
    /// The argument at a position of the `instantiate` in this slot.
    Instantiation(usize, usize, usize, Argument),
    /// The argument of a `serves`: its declaration, slot and position.
    Served(usize, (usize, usize, usize), Argument),
}

fn has_any_declared_deferred(program: &Program) -> bool {
    for module in &program.modules {
        for detail in &module.details {
            let has = match detail {
                Detail::Constant(ty) => type_has_deferred_query(ty),
                Detail::Struct(read) => {
                    read.generics.iter().any(|generic| {
                        matches!(&generic.kind, GenericKind::Value(ty) if type_has_deferred_query(ty))
                    }) || read.parents.iter().any(type_has_deferred_query)
                        || read
                            .fields
                            .iter()
                            .any(|field| field.ty.as_ref().is_some_and(type_has_deferred_query))
                }
                Detail::Callable(signature) => {
                    signature.generics.iter().any(|generic| {
                        matches!(&generic.kind, GenericKind::Value(ty) if type_has_deferred_query(ty))
                    }) || signature
                        .parameters
                        .iter()
                        .any(|parameter| type_has_deferred_query(&parameter.ty))
                        || signature
                            .result
                            .as_ref()
                            .is_some_and(type_has_deferred_query)
                }
                Detail::Native(native) => native
                    .properties
                    .iter()
                    .any(|property| type_has_deferred_query(&property.ty)),
                Detail::Enum(_) | Detail::Plain => false,
            };
            if has {
                return true;
            }
        }
        if module.annotations().enumerate().any(|(slot, written)| {
            type_has_deferred_query(&written.ty)
                && is_declaration_level(program, module, module.annotation_keys[slot])
        }) {
            return true;
        }
        if module.delta_inputs.iter().any(|input| {
            type_has_deferred_query(&input.payload)
                && is_declaration_level(program, module, input.key)
        }) {
            return true;
        }
    }
    false
}

/// TYPE-18: queries in declaration headers settle before body typing.
/// Initializers and anonymous functions have their own typing context.
fn is_declaration_level(
    program: &Program,
    module: &crate::Module,
    key: crate::body::TermKey,
) -> bool {
    use crate::body::{OwnerRole, Slot, Term};
    if !module
        .declarations
        .iter()
        .any(|item| item.owner == Some(key.owner()))
    {
        return false;
    }
    let body = program.body_tree.owner(key.owner());
    // TYPE-18, GEN-14: a constructor annotation covers just its
    // specialized head. It belongs to the header only when that head
    // is the whole expression, as in a delta missing its call (ERR-9).
    match body.term(key.term()) {
        Term::Select { .. } => return false,
        Term::Apply {
            head: crate::body::terms::Head::Callable(_),
            ..
        } => {
            let site = body.term_site(key.term());
            let origin = body.origin(site);
            if origin.arguments.is_some()
                || origin.has_configuration
                || body
                    .use_at(site)
                    .is_some_and(|used| crate::body::walk::is_recovered(body, used.term))
            {
                return false;
            }
        }
        _ => {}
    }
    let root = body.parents.root(key.term());
    // TYPE-18: enum numbers and operator properties belong to the
    // header. Only a struct member's value is a field default.
    if matches!(root, Some(Slot::MemberValue(_))) && body.declaration.role == OwnerRole::Struct {
        return false;
    }
    !matches!(
        root,
        None | Some(
            Slot::Body
                | Slot::Expect(_)
                | Slot::ParamDefault(_)
                | Slot::ConfigDefault(_)
                | Slot::Value
        )
    ) && !std::iter::once(key.term())
        .chain(body.parents.ancestors(key.term()).map(|used| used.term))
        .any(|term| matches!(body.term(term), Term::Lambda { .. } | Term::Region { .. }))
}

/// An unresolved constant compares unequal even to itself. Only replacing
/// a query with a known value counts as progress through declaration dependencies.
#[derive(Default)]
pub(super) struct QueryPass {
    instance_dependent: bool,
    resolved: bool,
    /// What has been reported: where it is written and, for a default that is
    /// reported where it is taken, that place.
    diagnosed: HashSet<(Location, Option<Location>)>,
}

/// What a type that [`changed_slots`] visits belongs to.
#[derive(Clone, Copy)]
enum SlotPlace {
    /// The declaration at this position of its module.
    Declaration(usize),
    /// A type written at this key, or the operand of a delta there.
    Written(crate::body::TermKey),
}

/// What gives a type's new form, or `None` where it stays as it is.
type ChangeSlot<'c> = dyn FnMut(&crate::Module, SlotPlace, &Type) -> Option<Type> + 'c;

/// Each type that the declarations of `program` hold and that they write, as
/// `change` gives it, where it changes one; and whether a struct is changed.
fn changed_slots(program: &Program, change: &mut ChangeSlot<'_>) -> (Vec<SlotUpdate>, bool) {
    let mut updates = Vec::new();
    let mut struct_changed = false;
    for (index, module) in program.modules.iter().enumerate() {
        for (position, detail) in module.details.iter().enumerate() {
            let mut of = |ty: &Type| change(module, SlotPlace::Declaration(position), ty);
            let found = changed_detail(detail, (index, position), &mut of);
            struct_changed |= matches!(detail, Detail::Struct(_)) && !found.is_empty();
            updates.extend(found);
        }
        for (slot, (key, written)) in module.keyed_annotations().enumerate() {
            let next = change(module, SlotPlace::Written(key), &written.ty);
            updates.extend(next.map(|ty| SlotUpdate::Written(index, slot, ty)));
        }
        for (slot, input) in module.delta_inputs.iter().enumerate() {
            let next = change(module, SlotPlace::Written(input.key), &input.payload);
            updates.extend(next.map(|ty| SlotUpdate::DeltaInput(index, slot, ty)));
        }
    }
    (updates, struct_changed)
}

/// What `change` changes of the types that `detail`, of the declaration
/// `(module, declaration)`, holds.
fn changed_detail(
    detail: &Detail,
    (module, declaration): (usize, usize),
    change: &mut dyn FnMut(&Type) -> Option<Type>,
) -> Vec<SlotUpdate> {
    let mut updates = Vec::new();
    let mut add = |ty: &Type, slot: &dyn Fn(Type) -> SlotUpdate| {
        updates.extend(change(ty).map(slot));
    };
    match detail {
        Detail::Constant(ty) => add(ty, &|ty| SlotUpdate::Constant(module, declaration, ty)),
        Detail::Struct(read) => {
            for (slot, generic) in read.generics.iter().enumerate() {
                if let GenericKind::Value(ty) = &generic.kind {
                    add(ty, &|ty| {
                        SlotUpdate::StructGeneric(module, declaration, slot, ty)
                    });
                }
            }
            for (slot, parent) in read.parents.iter().enumerate() {
                add(parent, &|ty| {
                    SlotUpdate::StructParent(module, declaration, slot, ty)
                });
            }
            for (slot, field) in read.fields.iter().enumerate() {
                if let Some(ty) = &field.ty {
                    add(ty, &|ty| {
                        SlotUpdate::StructField(module, declaration, slot, ty)
                    });
                }
            }
        }
        Detail::Native(native) => {
            // NATIVE-6 and TYPE-18: member reads use these property types, so
            // they settle along with written types.
            for (slot, property) in native.properties.iter().enumerate() {
                add(&property.ty, &|ty| {
                    SlotUpdate::NativeProperty(module, declaration, slot, ty)
                });
            }
        }
        Detail::Callable(signature) => {
            for (slot, generic) in signature.generics.iter().enumerate() {
                if let GenericKind::Value(ty) = &generic.kind {
                    add(ty, &|ty| {
                        SlotUpdate::CallableGeneric(module, declaration, slot, ty)
                    });
                }
            }
            for (slot, parameter) in signature.parameters.iter().enumerate() {
                add(&parameter.ty, &|ty| {
                    SlotUpdate::CallableParam(module, declaration, slot, ty)
                });
            }
            if let Some(result) = &signature.result {
                add(result, &|ty| {
                    SlotUpdate::CallableResult(module, declaration, ty)
                });
            }
        }
        Detail::Enum(_) | Detail::Plain => {}
    }
    updates
}

/// TYPE-18: one pass over the declaration-level types with a deferred query.
fn resolve_pass(
    program: &Program,
    mut sink: Option<&mut Diagnostics>,
    pass: &mut QueryPass,
) -> (Vec<SlotUpdate>, bool) {
    changed_slots(program, &mut |module, place, ty| {
        if !type_has_deferred_query(ty) {
            return None;
        }
        if let SlotPlace::Written(key) = place
            && !is_declaration_level(program, module, key)
        {
            return None;
        }
        let next = resolve_type_declared(program, ty, sink.as_deref_mut(), pass);
        (next != *ty).then_some(next)
    })
}

fn apply_updates(program: &mut Program, updates: Vec<SlotUpdate>) {
    for update in updates {
        match update {
            SlotUpdate::Constant(module, decl, ty) => {
                if let Detail::Constant(slot) = &mut program.modules[module].details[decl] {
                    *slot = ty;
                }
            }
            SlotUpdate::StructGeneric(module, decl, slot, ty) => {
                if let Detail::Struct(read) = &mut program.modules[module].details[decl]
                    && let GenericKind::Value(target) = &mut read.generics[slot].kind
                {
                    *target = ty;
                }
            }
            SlotUpdate::StructParent(module, decl, slot, ty) => {
                if let Detail::Struct(read) = &mut program.modules[module].details[decl] {
                    read.parents[slot] = ty;
                }
            }
            SlotUpdate::StructField(module, decl, slot, ty) => {
                if let Detail::Struct(read) = &mut program.modules[module].details[decl] {
                    read.fields[slot].ty = Some(ty);
                }
            }
            SlotUpdate::NativeProperty(module, decl, slot, ty) => {
                if let Detail::Native(native) = &mut program.modules[module].details[decl] {
                    native.properties[slot].ty = ty;
                }
            }
            SlotUpdate::CallableGeneric(module, decl, slot, ty) => {
                if let Detail::Callable(signature) = &mut program.modules[module].details[decl]
                    && let GenericKind::Value(target) = &mut signature.generics[slot].kind
                {
                    *target = ty;
                }
            }
            SlotUpdate::CallableParam(module, decl, slot, ty) => {
                if let Detail::Callable(signature) = &mut program.modules[module].details[decl] {
                    signature.parameters[slot].ty = ty;
                }
            }
            SlotUpdate::CallableResult(module, decl, ty) => {
                if let Detail::Callable(signature) = &mut program.modules[module].details[decl] {
                    signature.result = Some(ty);
                }
            }
            SlotUpdate::Written(module, slot, ty) => {
                program.modules[module].resolve_annotation(slot, ty);
            }
            SlotUpdate::DeltaInput(module, slot, ty) => {
                program.modules[module].delta_inputs[slot].payload = ty;
            }
            SlotUpdate::KeyType(module, slot, ty) => {
                program.modules[module].key_type_inputs[slot].ty = ty;
            }
            SlotUpdate::StructApplication(module, slot, ty) => {
                program.modules[module].struct_applications[slot].1.ty = ty;
            }
            SlotUpdate::Application(module, slot, position, argument) => {
                program.modules[module].resolve_application(slot, position, argument);
            }
            SlotUpdate::Instantiation(module, slot, position, argument) => {
                program.modules[module].instantiation_checks[slot].arguments[position] = argument;
            }
            SlotUpdate::Served(module, (declaration, slot, position), argument) => {
                let served = &mut program.modules[module].served[declaration][slot];
                served.arguments[position].1 = argument;
            }
        }
    }
}

fn resolve_type_declared(
    program: &Program,
    ty: &Type,
    mut sink: Option<&mut Diagnostics>,
    pass: &mut QueryPass,
) -> Type {
    if !type_has_deferred_query(ty) {
        return ty.clone();
    }
    let part = |inner: &Type, sink: Option<&mut Diagnostics>, pass: &mut QueryPass| {
        Box::new(resolve_type_declared(program, inner, sink, pass))
    };
    match ty {
        Type::Named {
            widths,
            name,
            module,
            declaration,
            arguments,
            kind,
        } => {
            let read = match program.modules[*module].details.get(*declaration) {
                Some(Detail::Struct(read)) => Some(read),
                _ => None,
            };
            let arguments =
                &applied_defaults(program, (read, name), arguments, sink.as_deref_mut(), pass);
            let mut resolved_args: Vec<Argument> = Vec::with_capacity(arguments.len());
            for argument in arguments.iter() {
                let next = match argument {
                    Argument::Type(inner) => Argument::Type(resolve_type_declared(
                        program,
                        inner,
                        sink.as_deref_mut(),
                        pass,
                    )),
                    Argument::NoResult => Argument::NoResult,
                    Argument::Constant(constant)
                        if has_deferred_type_query(&constant.value)
                            && waiting_default(argument).is_none() =>
                    {
                        let (generic, map) = read
                            .map(|read| {
                                read.query_slot(&resolved_args, arguments.len(), widths.as_deref())
                            })
                            .unwrap_or_default();
                        let (expected, place) = match generic {
                            Some(generic) => {
                                let expected = match &generic.kind {
                                    GenericKind::Value(pattern) => {
                                        let substituted = substitute_within(pattern, &map);
                                        (!crate::declared::names_parameter(&substituted))
                                            .then_some(substituted)
                                    }
                                    _ => None,
                                };
                                (expected, Some(format!("`{}` of `{name}`", generic.name)))
                            }
                            None => (None, None),
                        };
                        let value = resolve_constant_declared(
                            program,
                            &constant.value,
                            expected.as_ref(),
                            place.as_deref(),
                            sink.as_deref_mut(),
                            pass,
                        );
                        Argument::Constant(Constant {
                            text: constant.text.clone(),
                            value,
                        })
                    }
                    Argument::Constant(_) => argument.clone(),
                };
                resolved_args.push(next);
            }
            Type::Named {
                widths: widths.clone(),
                name: name.clone(),
                module: *module,
                declaration: *declaration,
                arguments: resolved_args,
                kind: *kind,
            }
        }
        Type::List { element, size } => Type::List {
            element: part(element, sink.as_deref_mut(), pass),
            size: size.as_ref().map(|size| {
                if has_deferred_type_query(&size.value) {
                    let integer = Type::Scalar(Scalar::I64);
                    Constant {
                        text: size.text.clone(),
                        value: resolve_constant_declared(
                            program,
                            &size.value,
                            Some(&integer),
                            Some("a list's size"),
                            sink.as_deref_mut(),
                            pass,
                        ),
                    }
                } else {
                    size.clone()
                }
            }),
        },
        Type::RollingWindow {
            value,
            maximum,
            minimum,
        } => Type::RollingWindow {
            value: part(value, sink.as_deref_mut(), pass),
            maximum: if has_deferred_type_query(&maximum.value) {
                Constant {
                    text: maximum.text.clone(),
                    value: resolve_constant_declared(
                        program,
                        &maximum.value,
                        None,
                        Some("a window's size"),
                        sink.as_deref_mut(),
                        pass,
                    ),
                }
            } else {
                maximum.clone()
            },
            minimum: minimum.as_ref().map(|minimum| {
                if has_deferred_type_query(&minimum.value) {
                    Constant {
                        text: minimum.text.clone(),
                        value: resolve_constant_declared(
                            program,
                            &minimum.value,
                            None,
                            Some("a window's minimum size"),
                            sink.as_deref_mut(),
                            pass,
                        ),
                    }
                } else {
                    minimum.clone()
                }
            }),
        },
        Type::PackMember {
            pack,
            name,
            key,
            by_position,
            sequence,
        } => {
            let mut resolved = Type::PackMember {
                pack: *pack,
                name: name.clone(),
                key: if has_deferred_type_query(&key.value) {
                    Constant {
                        text: key.text.clone(),
                        value: resolve_constant_declared(
                            program,
                            &key.value,
                            None,
                            None,
                            sink.as_deref_mut(),
                            pass,
                        ),
                    }
                } else {
                    key.clone()
                },
                by_position: *by_position,
                sequence: sequence.as_ref().map(|types| {
                    types
                        .iter()
                        .map(|ty| resolve_type_declared(program, ty, sink.as_deref_mut(), pass))
                        .collect()
                }),
            };
            super::pack_lengths::normalize_pack_members(program, &mut resolved);
            resolved
        }
        Type::Tuple(elements) => Type::Tuple(
            elements
                .iter()
                .map(|element| resolve_type_declared(program, element, sink.as_deref_mut(), pass))
                .collect(),
        ),
        Type::Set(inner) => Type::Set(part(inner, sink, pass)),
        Type::Dict { key, value } => Type::Dict {
            key: part(key, sink.as_deref_mut(), pass),
            value: part(value, sink, pass),
        },
        Type::Endpoint(inner) => Type::Endpoint(part(inner, sink, pass)),
        Type::Atomic(inner) => Type::atomic(*part(inner, sink, pass)),
        Type::Delta(inner) => Type::delta(*part(inner, sink, pass)),
        Type::Result { value, error } => Type::Result {
            value: part(value, sink.as_deref_mut(), pass),
            error: part(error, sink, pass),
        },
        Type::Nullable(inner) => Type::Nullable(part(inner, sink, pass)),
        Type::Trace { cell, style } => Type::Trace {
            cell: part(cell, sink, pass),
            style: *style,
        },
        Type::Function(function) => {
            let mut function = function.as_ref().clone();
            for parameter in &mut function.parameters {
                let inner = parameter.ty_mut();
                *inner = resolve_type_declared(program, inner, sink.as_deref_mut(), pass);
            }
            function.result = function
                .result
                .as_ref()
                .map(|result| resolve_type_declared(program, result, sink, pass));
            Type::Function(Box::new(function))
        }
        _ => ty.clone(),
    }
}

fn resolve_constant_declared(
    program: &Program,
    value: &ConstantValue,
    expected: Option<&Type>,
    place: Option<&str>,
    sink: Option<&mut Diagnostics>,
    pass: &mut QueryPass,
) -> ConstantValue {
    match value {
        ConstantValue::DeferredTypeQuery(expr_at) => {
            evaluate_deferred_declared(program, (*expr_at, None), expected, place, sink, pass)
        }
        ConstantValue::Type(inner) if type_has_deferred_query(inner) => {
            ConstantValue::Type(Box::new(resolve_type_declared(program, inner, sink, pass)))
        }
        other => other.clone(),
    }
}

fn owned_arguments(map: &[(Location, &Argument)]) -> Vec<(Location, Argument)> {
    map.iter()
        .map(|&(at, argument)| (at, argument.clone()))
        .collect()
}

/// Where the default that `argument` waits for is written: one of a struct
/// named bare, kept until the declarations are read. With it the struct's name
/// in the application that a failure is reported at, if it is one's.
fn waiting_default(argument: &Argument) -> Option<(Location, Option<Location>)> {
    match argument {
        Argument::Constant(Constant {
            value: ConstantValue::DeferredDefaultQuery { at, applied_at },
            ..
        }) => Some((*at, *applied_at)),
        _ => None,
    }
}

/// A default, or an equality, that a struct named bare takes.
struct TakenDefault<'a> {
    /// What the parameters that have their values are given.
    instance: &'a [(Location, Argument)],
    /// The name of the parameter that takes it, and the text of it.
    spelling: (&'a str, &'a str),
    /// The struct's name in the application that a failure is reported at
    /// (GEN-2d, item 7). `None` where it is reported where it is written.
    applied_at: Option<Location>,
}

impl TakenDefault<'_> {
    /// The report of `why` at the application, where that is its place.
    fn refused(&self, why: NoDefault) -> Option<Diagnostic> {
        Some(why.report(self.spelling, "type", self.applied_at?))
    }
}

/// GEN-2d: the `arguments` of the struct `read`, called `name`, with each
/// default that waited for the declarations worked out in its owner's scope.
/// A default may name a parameter declared after its own, so each is read once
/// those it names, and those its type names, have their values. The reader has
/// reported a cycle already.
pub(super) fn applied_defaults<'a>(
    program: &Program,
    (read, name): (Option<&StructType>, &str),
    arguments: &'a [Argument],
    mut sink: Option<&mut Diagnostics>,
    pass: &mut QueryPass,
) -> Cow<'a, [Argument]> {
    if !arguments.iter().any(|one| waiting_default(one).is_some()) {
        return Cow::Borrowed(arguments);
    }
    let generic = |index| read.and_then(|read| read.taker(index, arguments.len()));
    // The position of each default that waits, where it is written, and the
    // parameters it names.
    let mut waiting: Vec<(usize, Location, Vec<Location>)> = (arguments.iter().enumerate())
        .filter_map(|(index, argument)| {
            let (at, _) = waiting_default(argument)?;
            let mut names: Vec<_> = (program.declared_query(at).iter())
                .flat_map(|(_, _, node)| node.generic_reads(program))
                .collect();
            if let Some(GenericKind::Value(pattern)) = generic(index).map(|own| &own.kind) {
                let all = read.iter().flat_map(|read| &read.generics);
                names.extend(
                    all.map(|other| other.at)
                        .filter(|at| crate::declared::mentions(pattern, &[*at])),
                );
            }
            Some((index, at, names))
        })
        .collect();
    let mut settled = arguments.to_vec();
    while !waiting.is_empty() {
        let waits = |at: &Location| {
            (waiting.iter()).any(|(other, ..)| generic(*other).is_some_and(|own| own.at == *at))
        };
        let next = (waiting.iter())
            .position(|(_, _, names)| !names.iter().any(waits))
            .unwrap_or(0);
        let (index, at, _) = waiting.remove(next);
        let known: Vec<(Location, &Argument)> = (settled.iter().enumerate())
            .filter(|(other, _)| {
                *other != index && !waiting.iter().any(|(waits, ..)| waits == other)
            })
            .filter_map(|(other, argument)| Some((generic(other)?.at, argument)))
            .collect();
        let expected = match generic(index).map(|own| &own.kind) {
            Some(GenericKind::Value(pattern)) => {
                let placed = substitute_within(pattern, &known);
                (!crate::declared::names_parameter(&placed)).then_some(placed)
            }
            _ => None,
        };
        let place = generic(index).map(|own| format!("`{}` of `{name}`", own.name));
        let instance = owned_arguments(&known);
        let text = match &arguments[index] {
            Argument::Constant(constant) => constant.text.as_str(),
            Argument::Type(_) | Argument::NoResult => "",
        };
        let taken = TakenDefault {
            instance: &instance,
            spelling: (generic(index).map_or("", |own| own.name.as_str()), text),
            applied_at: waiting_default(&arguments[index]).and_then(|(_, applied)| applied),
        };
        let value = evaluate_deferred_declared(
            program,
            (at, Some(&taken)),
            expected.as_ref(),
            place.as_deref(),
            sink.as_deref_mut(),
            pass,
        );
        if let Argument::Constant(constant) = &mut settled[index] {
            constant.value = value;
        }
    }
    Cow::Owned(settled)
}

/// Like [`applied_defaults`], reporting directly into the caller's
/// `diagnostics` sink so repeat evaluations preserve the caller's diagnostic
/// context (GEN-2d, TYPE-18).
pub(super) fn applied_defaults_into<'a>(
    program: &Program,
    (read, name): (Option<&StructType>, &str),
    arguments: &'a [Argument],
    diagnostics: &mut Diagnostics,
    pass: &mut QueryPass,
) -> Cow<'a, [Argument]> {
    applied_defaults(program, (read, name), arguments, Some(diagnostics), pass)
}

/// GEN-2d.8, TST-1: the default kept for the generic parameter at `at` of a
/// struct named bare ([`Program::bare_default`]), with its comparisons worked
/// out by the candidates that the struct's declaration sees. `None` where none
/// is kept. One that they do not tell stays deferred until the final pass,
/// since a later one may resolve the fields, and is then kept as written.
fn compared_default(program: &Program, at: Location, final_pass: bool) -> Option<ConstantValue> {
    let (owner, value) = program.bare_default(at)?;
    let module = program.module_of(owner)?;
    let test = (module.declarations.iter())
        .find(|declared| declared.owner == Some(owner))
        .is_some_and(|declared| declared.test_only);
    let constants = Constants::default();
    constants.see(crate::TestCandidateScope::of(program, module, test));
    let settled = crate::constant::settled_comparison(&value, program, &constants);
    Some(settled.unwrap_or(match final_pass {
        true => value,
        false => ConstantValue::DeferredDefaultQuery {
            at,
            applied_at: None,
        },
    }))
}

fn evaluate_deferred_declared(
    program: &Program,
    (expr_at, taken): (Location, Option<&TakenDefault<'_>>),
    expected: Option<&Type>,
    place: Option<&str>,
    mut sink: Option<&mut Diagnostics>,
    pass: &mut QueryPass,
) -> ConstantValue {
    let final_pass = sink.is_some();
    let instance = taken.map(|taken| taken.instance);
    let applied_at = taken.and_then(|taken| taken.applied_at);
    if taken.is_some()
        && let Some(value) = compared_default(program, expr_at, final_pass)
    {
        pass.resolved |= !has_deferred_type_query(&value);
        return value;
    }
    let pending = if taken.is_some() {
        ConstantValue::DeferredDefaultQuery {
            at: expr_at,
            applied_at,
        }
    } else {
        ConstantValue::DeferredTypeQuery(expr_at)
    };
    let arguments: Vec<_> = instance
        .unwrap_or_default()
        .iter()
        .map(|(at, arg)| (*at, arg))
        .collect();
    let Some((module, declaration, node)) = program.declared_query(expr_at) else {
        return if final_pass {
            ConstantValue::Unknown
        } else {
            pending
        };
    };
    let should_report = final_pass && pass.diagnosed.insert((expr_at, applied_at));
    let constants = Constants::default();
    let test = (module.declarations.get(declaration)).is_some_and(|declared| declared.test_only);
    constants.see(crate::TestCandidateScope::of(program, module, test));
    let mut depends_on_instance = false;
    let mut queries = Vec::new();
    outermost_type_queries(&node, &mut queries);
    for query in &queries {
        let query_at = Location::new(expr_at.file, query.span());
        let result = query_type_with_bindings(
            program,
            expr_at.file,
            query,
            instance.unwrap_or_default(),
            instance.is_none(),
            if should_report {
                sink.as_deref_mut()
            } else {
                None
            },
        );
        depends_on_instance |= matches!(result, QueryType::InstanceDependent(_));
        constants.remember_type(query_at, result);
    }
    let generics = match module.details.get(declaration) {
        Some(Detail::Callable(signature)) => signature.generics.as_slice(),
        Some(Detail::Struct(read)) => read.generics.as_slice(),
        _ => &[],
    };
    let parameter = |at: Location| {
        generics
            .iter()
            .find(|generic| generic.at == at)
            .and_then(|generic| match &generic.kind {
                GenericKind::Value(ty) => Some(ty.clone()),
                _ => None,
            })
    };
    let scope = Scope {
        program,
        file: expr_at.file,
        parameter: &parameter,
        arguments: &arguments,
        type_packs: &[],
        present: &[],
        constants: &constants,
    };
    let used = (node.owner, node.used);
    let read = match crate::constant::typed(used, expected, &scope) {
        // GEN-8c: a value function may make the comparison that waited for
        // its candidate (OPS-12).
        Err(Fault::NotConstant) => crate::constant::computed(used, expected, &scope)
            .ok()
            .filter(|read| read.evaluation_failed() || crate::constant::worked_out(&read.value))
            .ok_or(Fault::NotConstant),
        read => read,
    };
    let failed = read.as_ref().is_ok_and(Typed::evaluation_failed);
    let read = read.and_then(|read| crate::constant::fit(read, expected, program));
    let at_application = |why| taken.and_then(|taken| taken.refused(why));
    match read {
        Ok(value)
            if crate::constant::worked_out(&value)
                && !crate::constant::unselected(&value)
                && !has_deferred_type_query(&value) =>
        {
            pass.instance_dependent |= depends_on_instance;
            pass.resolved = true;
            value
        }
        _ if !final_pass => pending,
        Ok(_) => {
            if should_report && let (Some(sink), Some(place)) = (sink, place) {
                let used = (node.owner, node.used);
                let why = if failed {
                    NoDefault::Fails
                } else if constants.reads_left_out(program, used) {
                    NoDefault::LeftOut
                } else {
                    NoDefault::Unknown
                };
                sink.emit(at_application(why).unwrap_or_else(|| {
                    Refused::unvalued(program, used, failed, &constants).report(expr_at, place)
                }));
            }
            ConstantValue::Unknown
        }
        Err(Fault::NotConstant) => {
            if should_report && let (Some(sink), Some(place)) = (sink, place) {
                let why = Refused::NoConstant("it is known only when the program runs");
                sink.emit(
                    at_application(NoDefault::Unknown)
                        .unwrap_or_else(|| why.report(expr_at, place)),
                );
            }
            ConstantValue::Unknown
        }
        Err(fault) => {
            if should_report
                && let (Some(sink), Some(place), Some(expected)) = (sink, place, expected)
                // EXPR-9: one that repeats a member with what it is given fails
                // for this application. Any other fault is the default's own.
                && let Some(report) = Repeated::of(&fault)
                    .and_then(|repeated| at_application(NoDefault::Repeats(repeated)))
                    .or_else(|| fault.report(expr_at, place, expected))
            {
                sink.emit(report);
            }
            ConstantValue::Unknown
        }
    }
}

/// The type of a `type(e)` for an instance.
#[ext(InstanceQueries)]
impl Program {
    /// The written operand of a deferred value, whatever owns it: a
    /// declaration, a test or an instantiate item.
    pub(crate) fn deferred_source(&self, at: Location) -> Option<SourceUse> {
        let site = self.retained_operand(at)?;
        let root = Site {
            owner: site.owner,
            origin: self.body_tree.owner(site.owner).at,
        };
        let site = self.body_tree.outer_site(root, site);
        Some(self.at_site(site)?.retain())
    }

    /// The declaration of a deferred value, when it has one. A test
    /// or an instantiate item is read only under its own owner.
    pub(crate) fn declared_query(
        &self,
        at: Location,
    ) -> Option<(&crate::Module, usize, SourceUse)> {
        let source = self.deferred_source(at)?;
        let module = self.module_of(source.owner)?;
        let index = module
            .declarations
            .iter()
            .position(|decl| decl.owner == Some(source.owner))?;
        Some((module, index, source))
    }

    /// Whether the query at `at` is written in the body, or an `expect`
    /// line, of the declaration `owner`: what an instance reads again
    /// (GEN-7g, FN-20). A header or a default is no body (GEN-7).
    pub(crate) fn queries_in_body(&self, owner: crate::body::OwnerId, at: Location) -> bool {
        use crate::body::Slot;
        self.declared_query(at).is_some_and(|(_, _, query)| {
            let root = |term| self.body_tree.owner(owner).parents.root(term);
            query.owner == owner
                && matches!(root(query.used.term), Some(Slot::Body | Slot::Expect(_)))
        })
    }

    pub(crate) fn instance_query_type(
        &self,
        at: Location,
        bindings: &[(Location, Argument)],
    ) -> Option<Type> {
        if only_in_instance(at, bindings) {
            return None;
        }
        if bindings.iter().any(|(_, arg)| match arg {
            Argument::Type(ty) => ty.identity().is_none(),
            Argument::Constant(c) => c.value.key().is_none(),
            Argument::NoResult => false,
        }) {
            return None;
        }
        // A declaration cycle cannot acquire an identity by reading itself.
        thread_local! {
            static READING: RefCell<Vec<Location>> = const { RefCell::new(Vec::new()) };
        }
        READING.with(|reading| {
            if reading.borrow().contains(&at) {
                return None;
            }
            let (_, _, query) = self.declared_query(at)?;
            reading.borrow_mut().push(at);
            let answer = query_type_with_bindings(self, at.file, &query, bindings, false, None);
            reading.borrow_mut().pop();
            match answer {
                QueryType::Resolved(ty) => Some(ty),
                _ => None,
            }
        })
    }
}

impl<'a> Typer<'a> {
    /// TYPE-18, GEN-7: restore the captured local types after substitution.
    /// The resolved reference identifies the binding even under shadowing.
    /// A local the capture marks for replay ([`replayed`]) is typed from
    /// its initializer, found in `index`, under these bindings, which
    /// evaluates nothing.
    /// Any other local left out, and a replayed one that can be null,
    /// stays undeclared: the query is not settled here, and waits for
    /// the instance's reread.
    fn declare_query_locals(
        &mut self,
        query: &SourceUse,
        bindings: &[(Location, Argument)],
        index: &HashMap<Span, crate::body::Use>,
    ) {
        /// The references left to read under one root, and the replayed
        /// local whose initializer the root is, declared once they are read.
        struct Replay {
            references: std::vec::IntoIter<crate::body::Use>,
            local: Option<(Location, LocalKind, String, crate::body::Use)>,
        }
        let body = query.body();
        let bound: HashMap<Location, &Argument> = bindings
            .iter()
            .map(|(at, argument)| (*at, argument))
            .collect();
        let references = |root| {
            crate::body::walk::references(body, root)
                .collect::<Vec<_>>()
                .into_iter()
        };
        // ERR-12: a replay that declares nothing would declare nothing
        // again. Each local is replayed at most once in a read.
        let mut replayed = HashSet::new();
        // An initializer's locals are declared before it is read. The
        // stack, not recursion, holds each pending initializer.
        let mut pending = vec![Replay {
            references: references(query.used),
            local: None,
        }];
        while let Some(replay) = pending.last_mut() {
            let Some(reference) = replay.references.next() else {
                let Some(Replay {
                    local: Some((at, kind, name, value)),
                    ..
                }) = pending.pop()
                else {
                    continue;
                };
                #[cfg(test)]
                REPLAYS.set(REPLAYS.get() + 1);
                let ty = self.in_type_query(|typer| typer.read_source(&query.to(value), None).ty);
                // ERR-12: where its type was unknown, the declaration
                // could not tell whether a null test guards the query.
                if !matches!(ty, Type::Nullable(_)) {
                    self.declare(&name, at, kind, ty, true);
                }
                continue;
            };
            let Some(Binding::Local { at, kind }) =
                self.env.program.binding_of(query.owner, reference)
            else {
                continue;
            };
            if *kind == LocalKind::GenericParameter || self.flow.declared().contains_key(at) {
                continue;
            }
            let Some(name) = crate::body::walk::name(body, reference) else {
                continue;
            };
            match bound.get(at) {
                Some(Argument::Type(ty)) => {
                    self.declare(&name.text, *at, *kind, ty.clone(), true);
                }
                Some(Argument::NoResult) if replayed.insert(*at) => {
                    if let Some(&value) = index.get(&at.span) {
                        pending.push(Replay {
                            references: references(value),
                            local: Some((*at, *kind, name.text.to_string(), value)),
                        });
                    }
                }
                _ => {}
            }
        }
    }

    /// TYPE-18, GEN-7: capture only bindings the cold operand uses. An
    /// unrelated generic may remain open in a membership trial. A default
    /// likewise need not depend on the parameter it supplies.
    ///
    /// Where the capture cannot be read in a trial, only the generic
    /// arguments are kept and the instance's reread settles the query.
    fn query_bindings(
        &self,
        query: &SourceUse,
        local_type: CapturedLocalType,
    ) -> Vec<(Location, Argument)> {
        let signature = self.env.signature;
        let deferred = || {
            signature
                .generics
                .iter()
                .map(query_binding)
                .chain([waits(query.at())])
                .collect()
        };
        // The parameters' locations, indexed once for the whole capture,
        // so ruling out each local does not scan them all (#1895).
        let parameters: HashSet<Location> = signature.parameters.iter().map(|p| p.at).collect();
        #[cfg(test)]
        PARAMETER_PROBES.set(PARAMETER_PROBES.get() + parameters.len());
        let mut used = HashSet::new();
        let mut locals = Vec::new();
        let mut replays = Vec::new();
        // The query, then each initializer replayed for it.
        let mut index = None;
        let mut roots = vec![(query.used, false)];
        while let Some((root, in_initializer)) = roots.pop() {
            for reference in crate::body::walk::references(query.body(), root) {
                let Some(Binding::Local { at, .. }) =
                    self.env.program.binding_of(query.owner, reference)
                else {
                    continue;
                };
                let declared = self.flow.declared().get(at).copied();
                let present = declared.is_some_and(|id| self.flow.proves_presence(id));
                // ERR-12: a guard at the query may postdate the local whose
                // initializer reads this binding. Replay reads it unrefined.
                if in_initializer && present {
                    return deferred();
                }
                // A generic parameter is recorded as used, and has no local.
                if !used.insert(*at) {
                    continue;
                }
                let Some(id) = declared else {
                    continue;
                };
                // TYPE-18, ERR-12, FN-12: replay starts outside the guard
                // and hook. A payload read also needs its captured type.
                #[cfg(test)]
                PARAMETER_PROBES.set(PARAMETER_PROBES.get() + 1);
                if !present && !self.reads_payload(id) && parameters.contains(at) {
                    continue;
                }
                if self.flow.provisional_locals().contains_key(&id) {
                    // GEN-7 I3, TYPE-18: a provisional operator result can
                    // change in the instance. Capture what its initializer
                    // reads, and type the initializer where the query is read.
                    let index = index.get_or_insert_with(|| initializers(query.body()));
                    match index.get(&at.span).copied() {
                        // A guard can refine what the initializer gives.
                        Some(value) if !present => {
                            roots.push((value, true));
                            replays.push(*at);
                        }
                        _ => return deferred(),
                    }
                    continue;
                }
                locals.push((*at, local_type(self, id)));
            }
        }
        let visible: Vec<_> = signature
            .generics
            .iter()
            .filter(|generic| {
                let mentions = |ty: &Type| super::inference::mentions(ty, &[generic.at]);
                used.contains(&generic.at)
                    || signature
                        .parameters
                        .iter()
                        .any(|p| used.contains(&p.at) && mentions(&p.ty))
                    || locals.iter().any(|(_, ty)| mentions(ty))
            })
            .collect();
        // TYPE-18, GEN-13: a local's type can hold an earlier capture, so
        // each capture can repeat all before it. Weigh the query before
        // copying, with room for the type that holds it.
        let query_weight = locals
            .iter()
            .map(|(_, ty)| crate::declared::weight(ty))
            .fold(1 + visible.len() + replays.len(), usize::saturating_add);
        if query_weight >= crate::declared::WEIGHT {
            return deferred();
        }
        // Capture only types, so no initializer runs in the query.
        visible
            .into_iter()
            .map(query_binding)
            .chain(
                locals
                    .into_iter()
                    .map(|(at, ty)| (at, Argument::Type(ty.into_owned()))),
            )
            .chain(replays.into_iter().map(replayed))
            .collect()
    }

    /// Whether `value` is worked out, with no comparison or `type(e)` in it
    /// that waits (OPS-12, TYPE-18).
    pub(super) fn settled_constant(&self, node: super::Written<'_>, value: &ConstantValue) -> bool {
        crate::constant::worked_out(value)
            && !crate::constant::unsettled_comparison(
                value,
                self.env.program,
                self.constants_at(node),
            )
            && !crate::constant::has_deferred_type_query(value)
    }

    /// Evaluates the deferred constant expression at `expr_at` in the current
    /// body scope (or in its owning file if it came from a declaration default),
    /// emitting operand diagnostics rather than swallowing them (TYPE-18, GEN-8).
    pub(super) fn resolve_deferred_constant_with(
        &mut self,
        expr_at: Location,
        written: Option<super::Written<'_>>,
        expected: Option<&Type>,
        place: Option<&str>,
        (local_type, report_repeat): (CapturedLocalType, ReportRepeatedArgument),
    ) -> ConstantValue {
        let Some(node) = self.constant_queries(expr_at, written, local_type) else {
            return ConstantValue::Unknown;
        };
        let refused = |why: Refused| place.map(|place| why.report(expr_at, place));
        let read = match self.read_value(node, expected) {
            // GEN-8c: a value function may make the comparison that waited
            // for its candidate (OPS-12).
            Err(Fault::NotConstant) => self.checked_value(node, expected),
            read => read,
        };
        let report = match read {
            Ok(value) if self.settled_constant(node, &value) => return value,
            Ok(_) => {
                let why = self.not_constant(&read, node, expected);
                if matches!(why, Some(Refused::Fails))
                    && let Some(place) = place
                    && report_repeat(
                        self,
                        node,
                        &super::operands::constant_text(&node.retain()),
                        place,
                        expr_at,
                    )
                {
                    return ConstantValue::Unknown;
                }
                why.and_then(refused)
            }
            Err(Fault::NotConstant) => refused(Refused::NoConstant(
                "it is known only when the program runs",
            )),
            Err(fault) => place
                .zip(expected)
                .and_then(|(place, ty)| fault.report(expr_at, place, ty)),
        };
        // A loop name can fail at the same source in several passes.
        if let Some(report) = report {
            self.results.diagnostics.emit(report);
        }
        ConstantValue::Unknown
    }

    /// Remember TYPE-18 queries before a deferred constant is evaluated.
    fn constant_queries(
        &mut self,
        expr_at: Location,
        written: Option<super::Written<'_>>,
        local_type: CapturedLocalType,
    ) -> Option<super::Written<'a>> {
        let root = self.env.read_root();
        let source = written
            .map(super::Written::site)
            .or_else(|| self.env.program.retained_operand(expr_at))
            .filter(|site| site.owner == root.owner);
        let node = if let Some(site) = self.carried_site(source) {
            let node = self.env.program.at_site(site)?.retain();
            self.remember_type_queries_with(&node, local_type);
            node
        } else if let Some((_, _, node)) = self.env.program.declared_query(expr_at) {
            let mut queries = Vec::new();
            outermost_type_queries(&node, &mut queries);
            for query in &queries {
                let query_at = Location::new(expr_at.file, query.span());
                if self.constants.remembered_type(query_at).is_none() {
                    let result = query_type_into(
                        self.env.program,
                        expr_at.file,
                        query,
                        Some(self.results.diagnostics),
                    );
                    let previous = self.constants.remember_type(query_at, result);
                    self.type_query_locations.push((query_at, previous));
                }
            }
            node
        } else {
            return None;
        };
        Some(self.env.program.operand_use(node.owner, node.used))
    }

    /// TYPE-18: an operand disappears from the typed expression. Keep the
    /// bindings it introduces (UNIT-12) and its callbacks (FN-7, ERR-10).
    /// The pool check needs the enclosing locals as well (TIME-13).
    fn keep_query_facts(&self, query: &SourceUse, value: &crate::hir::Expr, first: usize) {
        let locals = self.flow.locals();
        self.results
            .record_warning_reads(&locals[first..], |visit| value.walk(visit));
        let given = (self.env.instance(), &*self.env.generic_locations());
        self.env.program.keep_cold_pools(
            query.at(),
            (query.owner, query.used),
            value,
            locals,
            given,
        );
    }

    /// TYPE-18: check a cold `type(e)` operand without runtime effects,
    /// preserving operand diagnostics while discarding local mutations.
    pub(super) fn type_query_operand_with(
        &mut self,
        query: &SourceUse,
        local_type: CapturedLocalType,
    ) -> (Type, QueryType) {
        let at = query.at();
        if let Some(known) = self.constants.remembered_type(at) {
            let ty = match &known {
                QueryType::Resolved(resolved) => resolved.clone(),
                QueryType::Reported | QueryType::InstanceDependent(_) | QueryType::Unresolved => {
                    Type::Unknown
                }
            };
            return (ty, known);
        }
        let mut mark = self.mark();
        // A cold block may assign an existing local or its capability alias (TYPE-18).
        let querying = self.modes.type_query();
        let enclosing_selection = self.results.set_nested_query_selects(false);
        let selections_before = self.results.selections().len();
        let (ty, new_errors, selects, operand) = self.in_type_query(|typer| {
            let operand = query
                .operand(Operand::Sole)
                .map(|node| typer.read_source(&node, None));
            let provisional_result = operand
                .as_ref()
                .and_then(|value| typer.provisional_type(value, selections_before))
                .is_some();
            let ty = operand
                .as_ref()
                .map_or(Type::Unknown, |value| value.ty.clone());
            let new_errors = typer.results.diagnostics.as_slice()[mark.results.diagnostics..]
                .iter()
                .any(|report| report.severity == Severity::Error);
            // The outer descriptor can contain this query as a nominal argument.
            // Retain its need for selection without adding its calls to runtime HIR.
            let selects = provisional_result || typer.results.nested_query_selects();
            typer
                .results
                .set_nested_query_selects(enclosing_selection || (querying && selects));
            typer.results.discard_selections(&mark.results);
            if let Some(value) = &operand {
                typer.keep_query_facts(query, value, mark.flow.locals().len());
            }
            // TYPE-18 evaluates nothing of the operand. Its local
            // effects and deferred calls do not belong to the body.
            typer.restore_read(&mut mark, false);
            (ty, new_errors, selects, operand)
        });
        // OPS-2: the operand's callbacks are checked by its reading, or,
        // where those checks wait, kept for them, as the query becomes
        // its type (FN-17).
        if let Some(operand) = operand {
            self.keep_deferred_body(at, &[crate::hir::Stmt::Expr(operand)]);
        }
        let has_unknown = ty.any_part(&|part| matches!(part, Type::Unknown | Type::Hole), &|_| {
            false
        });
        let result = if new_errors {
            QueryType::Reported
        } else if !querying
            && selects
            && self.env.instance().is_empty()
            && self.env.inputs.pack_inputs.is_none()
            && !self.env.signature.generics.is_empty()
        {
            // GEN-7, TYPE-18: an open generic body's provisional operator
            // result cannot settle a Type-valued argument or its requirements.
            // Reread the cold operand with the concrete body and its locals.
            QueryType::InstanceDependent(self.query_bindings(query, local_type))
        } else if has_unknown {
            if self.results.diagnostics.has_errors() {
                QueryType::Reported
            } else if !self.env.signature.generics.is_empty()
                && self.env.instance().is_empty()
                && self.env.inputs.pack_inputs.is_none()
            {
                // TYPE-18, GEN-8: the operand of a cold query in a generic
                // body may select its result only in the concrete instance.
                // It still supplies a Type-valued constant here. Preserve the
                // partial operand type; the instance rereads the lexical query.
                QueryType::Resolved(ty.clone())
            } else {
                QueryType::Unresolved
            }
        } else if type_has_deferred_query(&ty) {
            QueryType::Unresolved
        } else {
            QueryType::Resolved(ty.clone())
        };
        let previous = self.constants.remember_type(at, result.clone());
        self.type_query_locations.push((at, previous));
        let value_ty = match &result {
            QueryType::Resolved(resolved) => resolved.clone(),
            QueryType::Reported | QueryType::InstanceDependent(_) | QueryType::Unresolved => {
                Type::Unknown
            }
        };
        (value_ty, result)
    }

    /// Pre-evaluates every outermost `type(...)` query inside `node` in the
    /// current lexical scope so `read_constant` reads their checked types.
    pub(super) fn remember_type_queries_with(
        &mut self,
        node: &SourceUse,
        local_type: CapturedLocalType,
    ) {
        let mut queries = Vec::new();
        outermost_type_queries(node, &mut queries);
        for query in &queries {
            self.type_query_operand_with(query, local_type);
        }
    }
}

/// EXPR-15, TYPE-18: both edges to each indexed place reach the
/// same query. Only the outer query is read here.
#[test]
fn compound_places_visit_one_outer_query() {
    use crate::body::{OwnerId, Slot};
    let tree = crate::tests::store(concat!(
        "module m\nconst fn f() {\n",
        "    var cells = [1, 2]\n",
        "    cells[{ cells[{ let t = type(type(1))\n",
        "        0 }] += 1\n",
        "        0 }] += 1\n}\n",
    ));
    let owner = OwnerId(0);
    let root = SourceUse {
        owner,
        used: tree.owner(owner).root(Slot::Body).unwrap(),
        store: tree,
    };
    let mut queries = Vec::new();
    outermost_type_queries(&root, &mut queries);
    assert_eq!(queries.len(), 1);
    assert_eq!(queries[0].view().text(), "type(type(1))");
}

/// TYPE-18: an enum member or operator property can hold a query
/// in its header. The same expression in a field default is deferred.
#[test]
fn member_queries_keep_their_declaration_level() {
    for (declaration, header) in [
        ("enum E { A = f<type(x)>() }", true),
        (
            "operator op<T>(lhs: T, rhs: T) -> T properties<i64> { identity = f<type(x)>() }",
            true,
        ),
        ("struct S { a: i64 = f<type(x)>() }", false),
    ] {
        let source = format!(
            "module m\nconst fn f<const T: Type>() -> i64 => 1\nconst x: i64 = 1\n{declaration}\n"
        );
        let program = crate::tests::analyse_callback(&source);
        let start = source.find("type(x)").unwrap() as u32;
        let at = Location::new(
            program.modules[0].files[0].file,
            hgl_source::Span::new(start, start + 7),
        );
        let (_, _, node) = program.declared_query(at).unwrap();
        let key = crate::body::TermKey::new(node.owner, node.used.term);
        assert_eq!(
            is_declaration_level(&program, &program.modules[0], key),
            header,
            "{declaration}"
        );
    }
}

/// TYPE-18, GEN-7 D2: the tag reads `marker`'s result through a chain of
/// aliases, each a provisional local the capture and each trial replay.
#[cfg(test)]
fn alias_chain(length: usize) -> String {
    alias_chain_with(length, 0)
}

/// [`alias_chain`], where `probe` also takes `parameters` unused `i64`s.
#[cfg(test)]
fn alias_chain_with(length: usize, parameters: usize) -> String {
    alias_chain_capturing(length, parameters, 0)
}

/// [`alias_chain_with`], where the query also reads `captured` locals
/// that are no operator results, so are captured by type.
#[cfg(test)]
fn alias_chain_capturing(length: usize, parameters: usize, captured: usize) -> String {
    let unused: String = (1..=parameters)
        .map(|parameter| format!(", p{parameter}: i64"))
        .collect();
    let aliases: String = (1..=length)
        .map(|alias| format!("    let x{alias} = x{}\n", alias - 1))
        .chain((1..=captured).map(|local| format!("    let y{local} = v\n")))
        .collect();
    let locals: String = (1..=captured).map(|local| format!(", y{local}")).collect();
    let read = if captured == 0 {
        format!("x{length}")
    } else {
        format!("keep(x{length}, (0{locals}))")
    };
    // Unrelated declarations, each with written types, in the same module.
    let others: String = (0..length)
        .map(|other| format!("const fn other{other}(x: i64) -> i64 => x\n"))
        .collect();
    format!(
        r#"{others}struct Tag<const K: Type> {{ rank: i64 }}
const fn values<T>() -> list<T> => []
operator descriptor<I, O>(input: I) -> O
impl const fn descriptor(input: list<i64>) -> bool => true
impl const fn descriptor(input: list<str>) -> str => ""
operator marker<A, R>(a: A) -> R
impl const fn marker<A>(a: A) -> i64 => 42
impl const fn marker(a: str) -> bool => false
const fn keep<A, B>(a: A, b: B) -> A => a
const fn probe<T>(v: T, a: Tag<type(descriptor(values<T>()))>{unused}) -> bool
    requires T in {{i64, str}} {{
    let xs = values<T>()
    let x0 = marker(v)
{aliases}    let tag = Tag<type(descriptor(keep(xs, {read})))>(rank: 1)
    return (tag, 1) == (a, 1)
}}
"#
    )
}

/// TYPE-18, GEN-7: a capture or a replay walks its owner for initializers
/// once, however long the chain of aliases it follows (#1846).
#[test]
fn an_alias_chain_walks_its_owner_once_per_read() {
    let walks = |length: usize| {
        let (diagnostics, walks) = crate::tests::analyse_with_core(
            &alias_chain(length),
            || INITIALIZER_WALKS.set(0),
            || INITIALIZER_WALKS.get(),
        );
        assert!(!diagnostics.has_errors(), "{diagnostics:?}");
        walks
    };
    let short = walks(2);
    assert!(short > 0);
    assert_eq!(walks(40), short);
}

/// ERR-12, TYPE-18: each local reads the one before it twice, and each
/// is nullable in the instance, so its replay declares nothing.
#[cfg(test)]
fn nullable_chain(length: usize) -> String {
    let chain: String = (1..=length)
        .map(|local| format!("    let x{local} = maybe(both(x{0}, x{0}, v))\n", local - 1))
        .collect();
    format!(
        r#"struct Tag<const K: Type> {{ rank: i64 }}
operator maybe<A, R>(a: A) -> R
impl const fn maybe<A>(a: A) -> i64? => 1
impl const fn maybe(a: str) -> str? => "s"
const fn both<A, B, C>(a: A, b: B, c: C) -> C => c
const fn probe<T>(v: T) -> bool requires T in {{i64, str}} {{
    let x0 = maybe(v)
{chain}    let tag = Tag<type(x{length})>(rank: 1)
    return (tag, 1) == (Tag<type(0)>(rank: 1), 1)
}}
"#
    )
}

/// ERR-12, TYPE-18: a replay that declares nothing is not repeated in
/// the same read, so a chain that reads each local twice replays each
/// once (#1846).
#[test]
fn a_failed_replay_is_not_repeated() {
    let replays = |length: usize| {
        crate::tests::analyse_with_core(
            &nullable_chain(length),
            || REPLAYS.set(0),
            || REPLAYS.get(),
        )
        .1
    };
    let (short, long) = (replays(4), replays(12));
    assert!(short > 0);
    // Each read replays each local once: three times the locals, at most
    // three times the replays. Repeated, it would be 2^8 times as many.
    assert!(long <= 3 * short, "{short} {long}");
}

/// TYPE-18, GEN-7 D2: a projection finds whether each written type or
/// call lies under the query or a replayed initializer with one search,
/// so its work grows with the module and the chain, not their product.
#[test]
fn a_projection_searches_its_roots_once_per_term() {
    let probes = |length: usize| {
        let (diagnostics, probes) = crate::tests::analyse_with_core(
            &alias_chain(length),
            || super::tables::PROJECTION_PROBES.set(0),
            || super::tables::PROJECTION_PROBES.get(),
        );
        assert!(!diagnostics.has_errors(), "{diagnostics:?}");
        probes
    };
    let (short, long) = (probes(10), probes(40));
    assert!(short > 0);
    // Four times the declarations and the roots: about three times the
    // comparisons with a search of the roots, over seven with a scan.
    assert!(long <= 5 * short, "{short} {long}");
}

/// TYPE-18, GEN-7: as parameters and aliases grow together, a capture
/// looks each local up in the parameters it indexed once, so its work
/// grows with them, not with their product (#1895).
#[test]
fn a_capture_indexes_the_parameters_once() {
    let probes = |length: usize| {
        let (diagnostics, probes) = crate::tests::analyse_with_core(
            &alias_chain_with(length, length),
            || PARAMETER_PROBES.set(0),
            || PARAMETER_PROBES.get(),
        );
        assert!(!diagnostics.has_errors(), "{diagnostics:?}");
        probes
    };
    let base = probes(0);
    let (short, long) = (probes(10) - base, probes(40) - base);
    assert!(short > 0);
    // Four times the parameters and the aliases: four times the probes
    // with an index, sixteen with a scan of the parameters for each.
    assert!(long <= 5 * short, "{short} {long}");
}

/// TYPE-18, GEN-7, GEN-13: a replay marker is no generic a parameter's
/// type names. Typing the parameters looks for none, so the work grows
/// with the parameters and the aliases, not with their product (#1895).
#[test]
fn parameters_are_typed_without_the_replay_markers() {
    let scans = |length: usize| {
        let (diagnostics, scans) = crate::tests::analyse_with_core(
            &alias_chain_with(length, length),
            || crate::declared::MENTION_SCANS.set(0),
            || crate::declared::MENTION_SCANS.get(),
        );
        assert!(!diagnostics.has_errors(), "{diagnostics:?}");
        scans
    };
    // Core and the rest of the module make the same scans at every length.
    let base = scans(0);
    let (short, long) = (scans(10) - base, scans(40) - base);
    assert!(short > 0);
    // Four times the chain: about four times the scans. Each parameter
    // looked for in each marker's binding would make it sixteen.
    assert!(long <= 5 * short, "{short} {long}");
}

/// TYPE-18, GEN-7, GEN-13: a local captured by type binds no generic
/// either, so typing the parameters looks for none of the captured
/// locals as parameters and locals grow together (#1895).
#[test]
fn parameters_are_typed_without_the_captured_locals() {
    let scans = |length: usize| {
        let (diagnostics, scans) = crate::tests::analyse_with_core(
            &alias_chain_capturing(1, length, length),
            || crate::declared::MENTION_SCANS.set(0),
            || crate::declared::MENTION_SCANS.get(),
        );
        assert!(!diagnostics.has_errors(), "{diagnostics:?}");
        scans
    };
    let base = scans(0);
    let (short, long) = (scans(10) - base, scans(40) - base);
    assert!(short > 0);
    // Four times the parameters and the locals: about four times the
    // scans. Each parameter looked for in each local's would be sixteen.
    assert!(long <= 5 * short, "{short} {long}");
}
