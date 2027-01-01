//! Type identities held as ordinary constants (TYPE-18, GEN-13).
//! Part of analysis; display spelling is separate from identity so
//! declarations with the same name in different modules stay distinct.

use crate::declared::MemberTypes;
use easy_ext::ext;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::ops::Range;
use std::rc::Rc;

use crate::body::{
    OwnerId, Term, TermKey, Use,
    terms::{Head, Primitive},
};
use hgl_diagnostics::{Category, Diagnostics, Location};

use crate::program_tables::{StoredTypes, TypeStorage};
use crate::type_parts::key_parameters;
use crate::types::StructWidths;
use crate::{
    Argument, ConstantValue, Detail, GenericKind, GenericParameter, NamedKind, Program, StructType,
    Type,
};

/// The existing generic-instance or type-size bound stopped a storage query.
/// This is a compiler limit, never evidence that a type stores no Type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TypeStorageLimit;

pub(crate) fn holds_or_report(
    program: &Program,
    ty: &Type,
    at: Location,
    diagnostics: &mut Diagnostics,
) -> bool {
    match program.holds_type_value(ty) {
        Ok(holds) => holds,
        Err(_) => {
            if !diagnostics.as_slice().iter().any(|report| {
                report.primary == at
                    && report.code
                        == hgl_diagnostics::Code::Catalogued(crate::codes::INSTANCE_LIMIT)
            }) {
                diagnostics.emit(crate::error(Category::Type, crate::codes::INSTANCE_LIMIT, at,
                    format!("checking stored generic types exceeds the compiler's {}-instance or type-size bound", crate::INSTANCES), "GEN-13"));
            }
            false
        }
    }
}

/// Generic parameters in the declaration's written order.
fn parameters(program: &Program, (module, declaration): (usize, usize)) -> &[GenericParameter] {
    match &program.modules[module].details[declaration] {
        Detail::Callable(signature) => &signature.generics,
        Detail::Struct(read) => &read.generics,
        _ => &[],
    }
}

/// TYPE-18 and GEN-7: a generic cold query needs the ordinary source reader
/// again with its concrete inputs. Its operand's calls never enter runtime
/// HIR, so placement cannot recover a newly selected result from those calls.
pub(crate) fn has_instance_query(program: &Program, declaration: (usize, usize)) -> bool {
    // A field, formal or result can carry another declaration's query into a
    // fit even where this body writes no query syntax of its own (TYPE-18).
    if program.deferred_type_fits.contains(&declaration) {
        return true;
    }
    matches!(
        &program.modules[declaration.0].details[declaration.1],
        Detail::Callable(signature) if !signature.generics.is_empty()
    ) && program
        .body_tree
        .owner(program.modules[declaration.0].declarations[declaration.1].typing_owner())
        .terms
        .iter()
        .any(|term| {
            matches!(
                term,
                Term::Apply {
                    head: Head::Primitive(Primitive::TypeQuery),
                    ..
                }
            )
        })
}

/// TYPE-18 and GEN-13: an unmarked function parameter may be a value named
/// Type. When its making call supplies a type kind, reject at its name.
pub(crate) fn instance_parameter_names(
    program: &Program,
    declaration: (usize, usize),
    arguments: &[Argument],
) -> Vec<hgl_diagnostics::Diagnostic> {
    parameters(program, declaration)
        .iter()
        .zip(arguments)
        .filter(|(generic, argument)| {
            generic.name == "Type"
                && generic.kind == GenericKind::Plain
                && (matches!(argument, Argument::Type(ty) if !matches!(ty, Type::Unknown | Type::Hole))
                    || matches!(argument, Argument::NoResult))
        })
        .map(|(generic, _)| {
            crate::error(
                Category::Name,
                crate::codes::NAME_RESERVED,
                generic.at,
                "the type parameter name `Type` is reserved for the descriptor type".to_string(),
                "TYPE-18",
            )
        })
        .collect()
}

#[cfg(test)]
thread_local! {
    static OWNER_VISITS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    static STORAGE_VISITS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    /// Containment ranges built by [`check_deltas`] on this thread (#1649).
    static ROOT_BUILDS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    /// Containment checks made by [`check_deltas`] on this thread (#1649).
    static CONTAINMENT_CHECKS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// TYPE-16 and TYPE-18, Proposed: a Type-containing value has no
/// temporal form and therefore no delta. Struct fields are resolved
/// before this check so declaration order does not affect it.
pub(crate) fn check_deltas(program: &Program, diagnostics: &mut Diagnostics) {
    for module in &program.modules {
        let store = &program.body_tree;
        // TYPE-16/18: the preorder range the type written at `outer` holds,
        // in its owner (#1649). A delta construction's value arguments are
        // no part of its written type. Found once per key and shared by
        // both passes: a construction is both a delta input and an
        // annotation at one key. A check is then one range test, whatever
        // the generic arity.
        let mut ranges: HashMap<TermKey, Range<u32>> = HashMap::new();
        let written_range = |outer: TermKey| -> Range<u32> {
            #[cfg(test)]
            ROOT_BUILDS.set(ROOT_BUILDS.get() + 1);
            let body = store.owner(outer.owner());
            let used = Use {
                term: outer.term(),
                at: body.term_site(outer.term()),
            };
            crate::read::written_type_range(body, used)
        };
        let order = |key: TermKey| store.origin(store.term_site(key)).source_order;
        // Whether the type written at `outer` holds `inner` (its owner and
        // preorder position): the key itself, or a term inside its range.
        let holds = |outer: TermKey, range: &Range<u32>, (inner, at): (TermKey, u32)| {
            #[cfg(test)]
            CONTAINMENT_CHECKS.set(CONTAINMENT_CHECKS.get() + 1);
            outer == inner || (outer.owner() == inner.owner() && range.contains(&at))
        };
        // TYPE-16/18: atomic, result and window normalization may have
        // erased the Delta node. Check its saved operand after fields resolve.
        let held: Vec<_> = module
            .delta_inputs
            .iter()
            .filter(|input| holds_or_report(program, &input.payload, input.at, diagnostics))
            .map(|input| (input.key, input.at, order(input.key)))
            .collect();
        for &(key, _, _) in &held {
            ranges.entry(key).or_insert_with(|| written_range(key));
        }
        // TYPE-16/18: a forbidden application can nest, where its operand
        // itself holds a Type (`delta<delta<Type>>`). The outermost
        // application stands for the ones inside it, so one such nesting
        // is reported once, at the operand as it is written. Nesting is
        // by owner and preorder, not by span (#1649).
        // Each held delta's range is looked up once, not per comparison.
        let outer: Vec<_> = held
            .iter()
            .map(|&(key, _, _)| (key, ranges[&key].clone()))
            .collect();
        let mut rejected: Vec<_> = held
            .iter()
            .filter(|&&(key, _, at)| {
                !outer.iter().any(|(containing, range)| {
                    *containing != key && holds(*containing, range, (key, at))
                })
            })
            .copied()
            .collect();
        for (key, written) in module.annotation_keys.iter().zip(module.annotations()) {
            let limits = std::cell::RefCell::new(Diagnostics::new());
            let forbidden = written.ty.any_part(
                &|part| matches!(part, Type::Delta(payload) if holds_or_report(program, payload, written.at, &mut limits.borrow_mut())),
                &|_| false,
            );
            for report in limits.into_inner().as_slice() {
                if !diagnostics.as_slice().contains(report) {
                    diagnostics.emit(report.clone());
                }
            }
            if !forbidden {
                continue;
            }
            // Keep checking normalized types too, without reporting a
            // containing type again for an explicit application above. A
            // construction's annotation is its own delta input's key, so
            // it adds no second report.
            let range = ranges.entry(*key).or_insert_with(|| written_range(*key));
            if !rejected
                .iter()
                .any(|&(inner, _, at)| holds(*key, range, (inner, at)))
            {
                rejected.push((*key, written.at, order(*key)));
            }
        }
        let mut rejected: Vec<_> = rejected.into_iter().map(|(_, at, _)| at).collect();
        let files: HashMap<_, _> = module
            .files
            .iter()
            .enumerate()
            .map(|(index, file)| (file.file, index))
            .collect();
        rejected.sort_by_key(|at| (files[&at.file], at.span.start, at.span.end));
        rejected.dedup();
        for at in rejected {
            diagnostics.emit(crate::error(
                Category::Shape,
                crate::codes::DELTA_UNSUPPORTED_SHAPE,
                at,
                "a value that holds a `Type` has no temporal form and no delta".to_string(),
                "TYPE-16",
            ));
        }
    }
}

/// Raw delta applications written in `owner`.
fn owner_deltas(
    program: &Program,
    owner: OwnerId,
) -> impl Iterator<Item = &crate::types::DeltaInput> {
    program
        .module_of(owner)
        .into_iter()
        .flat_map(|unit| &unit.delta_inputs)
        .filter(move |input| input.key.owner() == owner)
}

/// Declarations whose deltas, cold queries or deferred Type parameter names
/// need checking once a making call supplies their kinds (GEN-7/13, TYPE-16/18).
/// Feed the existing bounded instance traversal rather than walking calls again.
pub(crate) fn instance_declarations(program: &Program) -> Vec<(usize, usize)> {
    // TYPE-16a: normalization can erase a delta. Classify the raw
    // payloads once, including those written inside declaration bodies.
    let dependent: HashSet<_> = program
        .modules
        .iter()
        .flat_map(|unit| &unit.delta_inputs)
        .filter(|input| {
            #[cfg(test)]
            OWNER_VISITS.set(OWNER_VISITS.get() + 1);
            input.payload.any_part(
                &|part| matches!(part, Type::Parameter { .. } | Type::PackMember { .. }),
                &|constant| constant.value.key().is_none(),
            )
        })
        .map(|input| input.key.owner())
        .collect();
    let mut declarations = Vec::new();
    for (module, unit) in program.modules.iter().enumerate() {
        for (declaration, declared) in unit.declarations.iter().enumerate() {
            if has_instance_query(program, (module, declaration))
                || parameters(program, (module, declaration))
                    .iter()
                    .any(|generic| generic.name == "Type" && generic.kind == GenericKind::Plain)
                || dependent.contains(&declared.typing_owner())
            {
                declarations.push((module, declaration));
            }
        }
    }
    declarations
}

/// TYPE-16/18, Proposed: substitution cannot create a delta of a Type-containing
/// value, even where normalization erased the Delta node at its declaration.
/// `project` is the instance traversal's ordinary generic/pack substitution.
/// `judged` tells the terms this instance judges here: those of a branch that
/// a test of a type selects are [`written_deltas`]'s (GEN-7j).
pub(crate) fn instance_deltas(
    program: &Program,
    declaration: (usize, usize),
    judged: impl Fn(TermKey) -> bool,
    project: impl Fn(&Type) -> Option<Type>,
    diagnostics: &mut Diagnostics,
) {
    let owner = program.modules[declaration.0].declarations[declaration.1].typing_owner();
    written_deltas(program, owner, judged, project, diagnostics);
}

/// [`instance_deltas`] of the terms of `owner` that `judged` admits.
pub(crate) fn written_deltas(
    program: &Program,
    owner: OwnerId,
    mut judged: impl FnMut(TermKey) -> bool,
    project: impl Fn(&Type) -> Option<Type>,
    diagnostics: &mut Diagnostics,
) {
    for input in owner_deltas(program, owner).filter(|input| judged(input.key)) {
        if holds_or_report(program, &input.payload, input.at, diagnostics) {
            // The declaration already reported this concrete forbidden operand.
            continue;
        }
        let Some(payload) = project(&input.payload) else {
            continue;
        };
        // GEN-7 I9: TYPE-16 gives a `signal` no delta.
        if crate::signals::is_signal(&payload) {
            diagnostics.emit(
                crate::error(
                    Category::Shape,
                    crate::codes::DELTA_UNSUPPORTED_SHAPE,
                    input.at,
                    format!(
                        "`{}` is `{payload}` in this instance, which has no delta",
                        input.payload
                    ),
                    "TYPE-16",
                )
                .with_note("a `signal` has no payload, and publishes no value of its own"),
            );
            break;
        }
        if holds_or_report(program, &payload, input.at, diagnostics) {
            diagnostics.emit(crate::error(
                Category::Shape,
                crate::codes::DELTA_UNSUPPORTED_SHAPE,
                input.at,
                "this instance gives a delta operand that holds a `Type`, which has no temporal form or delta".to_string(),
                "TYPE-16",
            ));
            // ERR-9: one invalid type suffices to reject this instance.
            break;
        }
    }
}

/// The value parameters that the constants written in `ty` name.
pub(crate) fn constant_parameters(ty: &Type) -> HashSet<Location> {
    let found = RefCell::new(HashSet::new());
    ty.any_part(&|_| false, &|constant| {
        found.borrow_mut().extend(key_parameters(&constant.value));
        false
    });
    found.into_inner()
}

/// The structs whose fields lead to a type, the innermost first.
pub(crate) struct Through {
    id: (usize, usize),
    outer: Option<Rc<Through>>,
}

/// Whether the fields of the struct `id` are among those that lead `through`.
fn leads_through(mut through: Option<&Through>, id: (usize, usize)) -> bool {
    while let Some(at) = through {
        if at.id == id {
            return true;
        }
        through = at.outer.as_deref();
    }
    false
}

/// GEN-10c: the arguments of an application of `read` with each value that
/// is in none of `keys`, so that selects no stored pack member, as `0`: an
/// unused identity tag cannot grow a cycle.
fn selecting_state(
    read: &StructType,
    arguments: &[Argument],
    widths: Option<&[usize]>,
    keys: &HashSet<Location>,
) -> Vec<Argument> {
    let mut state = arguments.to_vec();
    let mut start = 0;
    for (slot, generic) in read.generics.iter().enumerate() {
        // GEN-10c: a pack takes any number of the arguments.
        let width = read.taken_in(slot, arguments, widths).len();
        let taken = start..start + width;
        start = taken.end;
        if matches!(generic.kind, GenericKind::Value(_)) && !keys.contains(&generic.at) {
            state[taken].fill(Argument::Constant(crate::Constant {
                text: "0".to_string(),
                value: ConstantValue::Int(0),
            }));
        }
    }
    state
}

/// The struct applications that one storage query has visited, with its bounds
/// (GEN-13). `U` is how the query uses what an application stores.
pub(crate) struct StorageVisits<U> {
    seen: HashSet<(String, Option<StructWidths>, U)>,
    instances: usize,
    /// Those with a parameter still free that their own fields lead back to.
    open_instances: usize,
}

// Derived, this would ask `U` for a default that no field needs.
impl<U> Default for StorageVisits<U> {
    fn default() -> Self {
        Self {
            seen: HashSet::new(),
            instances: 0,
            open_instances: 0,
        }
    }
}

/// The stored fields of a visited application, and the way to them.
type Entered = (Vec<Type>, Rc<Through>);

impl<U: Eq + std::hash::Hash> StorageVisits<U> {
    /// The stored fields of an application of the struct `read`, with the way
    /// to them, where no equal one was visited. `keys` are the parameters that
    /// select what it stores. An error is a bound that ends the query.
    pub(crate) fn enter(
        &mut self,
        program: &Program,
        read: &StructType,
        (id, name, arguments, widths): (
            (usize, usize),
            String,
            Vec<Argument>,
            Option<StructWidths>,
        ),
        (keys, usage): (&HashSet<Location>, U),
        through: Option<Rc<Through>>,
    ) -> Result<Option<Entered>, TypeStorageLimit> {
        let state = selecting_state(read, &arguments, widths.as_deref(), keys);
        // Reuse the existing GEN-13 depth and written-size guard before
        // computing or following another state.
        let key = crate::instance_set::bounded_instance_key(id, &state, &[], &[]);
        let state = Type::Named {
            widths: widths.clone(),
            name,
            module: id.0,
            declaration: id.1,
            arguments: state,
            kind: NamedKind::Struct,
        };
        // Two open applications can select different members. One that its own
        // fields lead back to, and that grows past a bound, is left to the
        // instances (GEN-7, TYPE-6).
        let recursive = state.identity().is_none() && leads_through(through.as_deref(), id);
        let Some(key) = key else {
            return if recursive {
                Ok(None)
            } else {
                Err(TypeStorageLimit)
            };
        };
        if !self.seen.insert((key, widths.clone(), usage)) {
            return Ok(None);
        }
        if recursive {
            self.open_instances += 1;
            if self.open_instances > crate::INSTANCES {
                return Ok(None);
            }
        } else {
            self.instances += 1;
            if self.instances > crate::INSTANCES {
                return Err(TypeStorageLimit);
            }
        }
        let mut fields = Vec::new();
        for projected in program.project_storage(read, &arguments, widths.as_deref()) {
            match projected {
                Some(ty) => fields.push(ty),
                None if recursive => {}
                None => return Err(TypeStorageLimit),
            }
        }
        Ok(Some((fields, Rc::new(Through { id, outer: through }))))
    }
}

/// What types a type stores.
#[ext(StoredTypeReads)]
impl StoredTypes {
    fn include(&mut self, other: Self) {
        self.type_value |= other.type_value;
        self.parameters.extend(other.parameters);
        self.indexed |= other.indexed;
        self.keys.extend(other.keys);
    }

    fn of(
        ty: &Type,
        program: &Program,
        structs: &HashMap<(usize, usize), StoredTypes>,
    ) -> StoredTypes {
        let mut result = Self::default();
        let mut add = |ty: &Type| result.include(Self::of(ty, program, structs));
        match ty {
            Type::TypeValue => result.type_value = true,
            Type::Parameter { at, .. } => {
                result.parameters.insert(*at);
            }
            Type::PackMember { .. } => {
                // Retain conditional storage instead of throwing away a key
                // whose generic value is supplied by a later application.
                // Each type that it can select may name a value too.
                result.indexed = true;
                result.keys.extend(constant_parameters(ty));
            }
            Type::Named {
                widths,
                module,
                declaration,
                arguments,
                kind: NamedKind::Struct,
                ..
            } => {
                let Some(info) = structs.get(&(*module, *declaration)) else {
                    return result;
                };
                result.type_value = info.type_value;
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
                // An indexed member can select any type of a pack, so a value
                // written in one can decide what is stored.
                if info.indexed {
                    for argument in arguments {
                        if let Argument::Type(ty) = argument {
                            result.keys.extend(constant_parameters(ty));
                        }
                    }
                }
                for at in &info.parameters {
                    let Some(slot) = read.generics.iter().position(|p| p.at == *at) else {
                        continue;
                    };
                    for argument in read.taken_in(slot, arguments, widths.as_deref()) {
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
            | Type::Atomic(element)
            | Type::Delta(element)
            | Type::Endpoint(element)
            | Type::Trace { cell: element, .. }
            | Type::RollingWindow { value: element, .. }
            | Type::Keyed(element, _)
            | Type::StripNull(element)
            | Type::Expansion {
                pattern: element, ..
            } => add(element),
            Type::Dict { key, value } => {
                add(key);
                add(value);
            }
            Type::Result { value, error } => {
                add(value);
                add(error);
            }
            Type::Function(function) => function.types().for_each(&mut add),
            Type::Named { .. }
            | Type::Scalar(_)
            | Type::Signal
            | Type::Error
            | Type::ErrorContext
            | Type::Unknown
            | Type::Hole => {}
        }
        result
    }
}

/// What types each struct stores.
#[ext(TypeStorageReads)]
impl TypeStorage {
    fn new(program: &Program) -> Self {
        let mut structs = HashMap::new();
        // TYPE-18: a field can gain stored types only when a struct
        // it names changes. Include names inside generic arguments too.
        let users = RefCell::new(HashMap::<_, Vec<_>>::new());
        let mut pending = VecDeque::new();
        for (module, unit) in program.modules.iter().enumerate() {
            for (declaration, detail) in unit.details.iter().enumerate() {
                let Detail::Struct(read) = detail else {
                    continue;
                };
                let id = (module, declaration);
                structs.insert(id, StoredTypes::default());
                pending.push_back(id);
                for field in &read.members {
                    field.ty.names_declaration(&|target| {
                        users.borrow_mut().entry(target).or_default().push(id);
                        false
                    });
                }
            }
        }
        let users = users.into_inner();
        let mut queued: HashSet<_> = pending.iter().copied().collect();
        while let Some(id @ (module, declaration)) = pending.pop_front() {
            queued.remove(&id);
            let Detail::Struct(read) = &program.modules[module].details[declaration] else {
                continue;
            };
            #[cfg(test)]
            STORAGE_VISITS.set(STORAGE_VISITS.get() + 1);
            let mut next = StoredTypes::default();
            for field in &read.members {
                next.include(StoredTypes::of(&field.ty, program, &structs));
            }
            if structs[&id] != next {
                structs.insert(id, next);
                if let Some(users) = users.get(&id) {
                    pending.extend(users.iter().copied().filter(|user| queued.insert(*user)));
                }
            }
        }
        Self { structs }
    }

    /// Check indexed dependencies at the application, retaining source key
    /// expressions in the cached fields rather than growing them in a fixed point.
    fn holds(&self, program: &Program, ty: &Type) -> Result<bool, TypeStorageLimit> {
        let start: (Type, Option<Rc<Through>>) = (ty.clone(), None);
        let mut pending = VecDeque::from([start]);
        let mut visits = StorageVisits::default();
        while let Some((ty, through)) = pending.pop_front() {
            let summary = StoredTypes::of(&ty, program, &self.structs);
            // This fact comes only from unconditional fields. Indexed
            // members never turn an entire forwarded pack into stored data.
            if summary.type_value {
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
                    let keys = &self.structs[&(module, declaration)].keys;
                    let id = (module, declaration);
                    let applied = (id, name, arguments, widths);
                    if let Some((fields, inside)) =
                        visits.enter(program, read, applied, (keys, ()), through)?
                    {
                        pending.extend(fields.into_iter().map(|ty| (ty, Some(inside.clone()))));
                    }
                }
                Type::Tuple(types) => {
                    pending.extend(types.into_iter().map(|ty| (ty, through.clone())));
                }
                Type::List { element, .. }
                | Type::Set(element)
                | Type::Nullable(element)
                | Type::Atomic(element)
                | Type::Delta(element)
                | Type::Endpoint(element)
                | Type::Trace { cell: element, .. }
                | Type::RollingWindow { value: element, .. } => {
                    pending.push_back((*element, through))
                }
                Type::Dict { key, value } => {
                    pending.push_back((*key, through.clone()));
                    pending.push_back((*value, through));
                }
                Type::Result { value, error } => {
                    pending.push_back((*value, through.clone()));
                    pending.push_back((*error, through));
                }
                Type::Function(function) => {
                    let types = function.types().cloned();
                    pending.extend(types.map(|ty| (ty, through.clone())));
                }
                _ => {}
            }
        }
        Ok(false)
    }
}

/// Whether a value holds a type value.
#[ext(TypeValues)]
impl Program {
    /// Whether an ordinary value of `ty` is known to hold a Type (TYPE-18,
    /// Proposed). The declared fields are complete before the first query;
    /// reuse their fixed point for every type and every emitted module.
    /// Unresolved generic keys are deferred to the making instance.
    /// Returns an error if the existing generic-instance or type-size limit
    /// prevents a decision. Callers must report or decline that case.
    pub fn holds_type_value(&self, ty: &Type) -> Result<bool, TypeStorageLimit> {
        let storage = self.type_value_storage.made_by(|| TypeStorage::new(self));
        storage.holds(self, ty)
    }
}

#[cfg(test)]
mod tests {
    use hgl_diagnostics::{Code, Diagnostics};
    use hgl_source::SourceMap;

    use super::{CONTAINMENT_CHECKS, ROOT_BUILDS};
    use crate::codes::DELTA_UNSUPPORTED_SHAPE;

    /// Analyses `text` as one module: the TYPE-16 report starts, the
    /// ranges built and the containment checks made.
    fn delta_checks(text: &str) -> (Vec<u32>, usize, usize) {
        let mut sources = SourceMap::new();
        let file = sources.add("m.hgl", text).expect("a source file");
        let mut diagnostics = Diagnostics::new();
        ROOT_BUILDS.set(0);
        CONTAINMENT_CHECKS.set(0);
        crate::tests::analyse_files(&sources, &[file], &mut diagnostics);
        let reports = diagnostics
            .as_slice()
            .iter()
            .filter(|d| d.code == Code::Catalogued(DELTA_UNSUPPORTED_SHAPE))
            .map(|d| d.primary.span.start)
            .collect();
        (reports, ROOT_BUILDS.get(), CONTAINMENT_CHECKS.get())
    }

    /// #1649: a forbidden struct delta construction is both a delta
    /// input and a forbidden annotation at one key. Its range is built
    /// once and shared by both passes. The annotation holds its own key,
    /// so it adds no report: one report per construction, at the
    /// outermost delta, the one nested in the third standing for none.
    #[test]
    fn a_construction_builds_its_range_once_and_reports_once() {
        let text = concat!(
            "module m\n",
            "struct Inner { value: Type }\n",
            "test scope {\n",
            "    let a = delta<Inner>(value: type(1))\n",
            "    let b = delta<Inner>(value: type(2))\n",
            "    let c = delta<delta<Inner>>(value: type(3))\n",
            "}\n",
        );
        let (reports, builds, _) = delta_checks(text);
        // Three constructions and the delta written inside the third.
        assert_eq!(builds, 4, "{reports:?}");
        let starts: Vec<u32> = [
            "delta<Inner>(value: type(1",
            "delta<Inner>(value: type(2",
            "delta<delta",
        ]
        .iter()
        .map(|at| text.find(at).expect("written") as u32)
        .collect();
        assert_eq!(reports, starts);
    }

    /// #1649: each containment check is one owner and preorder-range
    /// test, so their number does not grow with the generic arity of
    /// the annotations around the deltas.
    #[test]
    fn containment_checks_are_independent_of_generic_arity() {
        let module = |arity: usize| {
            let parameters: Vec<String> = (0..arity).map(|n| format!("T{n}")).collect();
            let fields: Vec<String> = (0..arity).map(|n| format!("f{n}: T{n}")).collect();
            let mut arguments = vec!["i64"; arity - 1];
            arguments.push("delta<Inner>");
            let wide = format!("Wide<{}>", arguments.join(", "));
            let many: Vec<String> = (0..12).map(|n| format!("m{n}: {wide}")).collect();
            format!(
                "module m\nstruct Inner {{ value: Type }}\nstruct Wide<{}> {{\n    {}\n}}\n\
                 struct Many {{\n    {}\n}}\n",
                parameters.join(", "),
                fields.join("\n    "),
                many.join("\n    "),
            )
        };
        let (narrow, _, narrow_checks) = delta_checks(&module(2));
        let (wide, _, wide_checks) = delta_checks(&module(48));
        assert_eq!(narrow.len(), 12, "one report per field");
        assert_eq!(wide.len(), 12, "one report per field");
        assert!(narrow_checks > 0);
        assert_eq!(narrow_checks, wide_checks);
    }

    /// TYPE-16a, TYPE-18: independent signatures need one owner lookup
    /// each, even when none of the delta payloads is generic.
    #[test]
    fn independent_delta_owners() {
        let mut text = String::from("module m\n");
        for n in 0..500 {
            text.push_str(&format!("const fn read{n}(x: delta<i64>) -> i64 => x\n"));
        }
        super::OWNER_VISITS.set(0);
        assert!(delta_checks(&text).0.is_empty());
        let visits = super::OWNER_VISITS.get();
        assert!((500..=1000).contains(&visits), "{visits}");
    }

    /// TYPE-18: a forward reference propagates storage to its users.
    #[test]
    fn forward_storage_chain() {
        let mut text = String::from("module m\n");
        for n in 1..100 {
            text.push_str(&format!("struct S{n} {{ next: S{} }}\n", n + 1));
        }
        text.push_str("struct S100 { descriptor: Type }\nconst fn f(x: delta<i64>) -> i64 => x\n");
        text.push_str("struct Bad { value: delta<S1> }\n");
        super::STORAGE_VISITS.set(0);
        assert_eq!(delta_checks(&text).0.len(), 1);
        let visits = super::STORAGE_VISITS.get();
        assert!((100..=202).contains(&visits), "{visits}");
    }
}
