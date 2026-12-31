//! Lexical facts for the analyser's body-tree readers (#1553).
//! The publication vectors keep diagnostic and dump order. Their keys
//! travel with the records through sorting and trial rollback (#1442).

use std::collections::{BinaryHeap, HashMap, HashSet};

use hgl_diagnostics::{Diagnostic, Location};
use hgl_source::{FileId, Span};

use crate::body::terms::{Head, Input, Operand, Primitive, Term, TypeConstructor};
use crate::body::{BodyStore, OwnerBody, OwnerId, Site, Slot, TermId, TermKey, Use, walk};
use crate::program::{
    Binding, Decision, Declaration, DeclarationKind, HiddenDeclaration, Module, NameUse,
    PairedDefaultName, PatternKey, PendingPattern, Phase, PreludeName, Program, Test,
};
use crate::program_tables::{ChangingSlots, Demands};
use crate::types::{Argument, ConstantValue, Type, WrittenType};

/// The results of declaration, GEN-4 binding, UNIT-10 resolution, GEN-14
/// decisions and FN-2 classification for a single import-free core.
pub struct CoreScope {
    declarations: Vec<Declaration>,
    tests: Vec<Test>,
    scope: HashMap<String, Vec<usize>>,
    instantiations: Vec<(usize, OwnerId)>,
    error_blocks: Vec<(usize, OwnerId)>,
    prelude_names: Vec<PreludeName>,
    uses: Vec<NameUse>,
    references: Vec<(OwnerId, Option<TermId>)>,
    bindings: HashMap<TermKey, Binding>,
    decisions: Vec<Decision>,
    decided: HashMap<TermKey, Option<bool>>,
    pack_key_loops: HashSet<TermKey>,
    hidden_callables: HashMap<Site, Vec<(Box<str>, Span, Location)>>,
    hidden_callable_sites: HashMap<TermKey, Site>,
    hidden_declarations: Vec<HiddenDeclaration>,
    contextual_type_reports: HashMap<TermKey, Vec<Diagnostic>>,
    default_type_reports: HashMap<TermKey, Vec<Diagnostic>>,
    phases: Vec<Option<Phase>>,
    sources: Vec<bool>,
}

impl CoreScope {
    /// Only a module with no imports can be resolved in isolation. Decline
    /// any application or test binds that would need separate relocation.
    pub fn freeze(module: Module) -> Option<Self> {
        if module.application
            || module.files.iter().any(|file| !file.imports.is_empty())
            || module.run.is_some()
            || !module.store.is_empty()
            || !module.binds.is_empty()
        {
            return None;
        }
        Some(Self {
            declarations: module.declarations,
            tests: module.tests,
            scope: module.scope,
            instantiations: module.instantiations,
            error_blocks: module.error_blocks,
            prelude_names: module.prelude_names,
            uses: module.uses,
            references: module.references,
            bindings: module.bindings,
            decisions: module.decisions,
            decided: module.decided,
            pack_key_loops: module.pack_key_loops,
            hidden_callables: module.hidden_callables,
            hidden_callable_sites: module.hidden_callable_sites,
            hidden_declarations: module.hidden_declarations,
            contextual_type_reports: module.contextual_type_reports,
            default_type_reports: module.default_type_reports,
            phases: module.phases,
            sources: module.sources,
        })
    }

    /// Populate a freshly assembled module. File, header, owner and
    /// declaration IDs are fixed. Only the path-sorted module index moves.
    pub fn install(&self, module: &mut Module, index: usize) {
        module.declarations.clone_from(&self.declarations);
        module.tests.clone_from(&self.tests);
        module.scope.clone_from(&self.scope);
        module.instantiations.clone_from(&self.instantiations);
        module.error_blocks.clone_from(&self.error_blocks);
        module.prelude_names.clone_from(&self.prelude_names);
        module.uses.clone_from(&self.uses);
        module.references.clone_from(&self.references);
        module.bindings.clone_from(&self.bindings);
        module.decisions.clone_from(&self.decisions);
        module.decided.clone_from(&self.decided);
        module.pack_key_loops.clone_from(&self.pack_key_loops);
        module.hidden_callables.clone_from(&self.hidden_callables);
        module
            .hidden_callable_sites
            .clone_from(&self.hidden_callable_sites);
        module
            .hidden_declarations
            .clone_from(&self.hidden_declarations);
        module
            .contextual_type_reports
            .clone_from(&self.contextual_type_reports);
        module
            .default_type_reports
            .clone_from(&self.default_type_reports);
        module.phases.clone_from(&self.phases);
        module.sources.clone_from(&self.sources);

        if index == 0 {
            return;
        }
        for declaration in &mut module.declarations {
            if let DeclarationKind::Implementation(_, Some(operator))
            | DeclarationKind::NativeCandidate(_, Some(operator)) = &mut declaration.kind
            {
                operator.module = index;
            }
        }
        // The publication list and the keyed lookup are independent copies.
        for binding in module
            .bindings
            .values_mut()
            .chain(module.uses.iter_mut().map(|u| &mut u.binding))
        {
            if let Binding::Declarations { module, .. } = binding {
                *module = index;
            }
        }
    }
}

/// UNIT-10: the reference use of a reference, specialization, construction
/// or selection. The latter three own a callee reference.
fn reference_use(body: &OwnerBody, used: Use) -> Use {
    let used = walk::own(body, used);
    walk::written_callee(body, used).unwrap_or(used)
}

/// UNIT-10: the reference term key of a reference, specialization,
/// construction or selection.
fn reference_key(store: &BodyStore, owner: OwnerId, used: Use) -> TermKey {
    let reference = reference_use(store.owner(owner), used);
    TermKey::new(owner, reference.term)
}

/// One owner's span in a file, paired with the running prefix maximum of
/// `span.end` so HIR-only queries find containing owners in O(log K).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct OwnerSpan {
    span: Span,
    max_end: u32,
    owner: OwnerId,
}

/// UNIT-12: index hidden-callable bindings recorded during resolution by
/// their binder site.
pub(crate) fn index_hidden_callables(
    entries: Vec<(Site, Box<str>, Span, Location)>,
) -> HashMap<Site, Vec<(Box<str>, Span, Location)>> {
    let mut indexed: HashMap<Site, Vec<(Box<str>, Span, Location)>> = HashMap::new();
    for (site, name, span, hidden) in entries {
        indexed.entry(site).or_default().push((name, span, hidden));
    }
    indexed
}

/// UNIT-12: mutable working copy of one module's hidden-callable bindings,
/// indexed once by `(owner, span) -> Site` (and `(file, span) -> Site` for an
/// application's shared store body) so every lookup goes straight to its binder
/// `Site` bucket in O(1) and disambiguates by name within it.
pub(crate) struct HiddenCallables {
    by_site: HashMap<Site, Vec<(Box<str>, Span, Location)>>,
    binder_sites: HashMap<(OwnerId, Span), Site>,
    store_sites: HashMap<(FileId, Span), Site>,
}

impl HiddenCallables {
    /// Remove and return the callable hidden by `name` at `span` in `owner`.
    pub(crate) fn take(&mut self, owner: OwnerId, name: &str, span: Span) -> Option<Location> {
        let site = self.binder_sites.remove(&(owner, span))?;
        self.take_at_site(site, name, span)
    }

    /// Remove and return the callable hidden by `name` at `at` in an
    /// application's shared store body.
    pub(crate) fn take_store(&mut self, name: &str, at: Location) -> Option<Location> {
        let site = self.store_sites.remove(&(at.file, at.span))?;
        self.take_at_site(site, name, at.span)
    }

    fn take_at_site(&mut self, site: Site, name: &str, span: Span) -> Option<Location> {
        let entries = self.by_site.get_mut(&site)?;
        let position = entries
            .iter()
            .position(|(entry_name, entry_span, _)| &**entry_name == name && *entry_span == span)?;
        let (_, _, hidden) = entries.swap_remove(position);
        if entries.is_empty() {
            self.by_site.remove(&site);
        }
        Some(hidden)
    }
}

/// UNIT-10: the binding of a reference, also available while the resolver
/// is still building the table. Wrappers share their inner term's binding.
pub(crate) fn binding_of(
    bindings: &HashMap<TermKey, Binding>,
    owner: OwnerId,
    reference: Use,
) -> Option<&Binding> {
    bindings.get(&TermKey::new(owner, reference.term))
}

impl Module {
    /// UNIT-10: the binding of a resolved reference.
    pub fn binding_of(&self, owner: OwnerId, reference: Use) -> Option<&Binding> {
        binding_of(&self.bindings, owner, reference)
    }

    /// GEN-14: whether a selection is a construction, when resolved.
    pub fn decided(&self, owner: OwnerId, used: Use) -> Option<bool> {
        self.decided
            .get(&TermKey::new(owner, used.term))
            .copied()
            .flatten()
    }
}

#[cfg(any(test, feature = "test_hooks"))]
thread_local! {
    /// Lexical table lookups, by single term or by region, on this thread.
    pub static LEXICAL_LOOKUPS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Some arguments of an application of a declaration (TYPE-25.8): those that
/// one parameter takes at the places from `start` to before `end`, of which a
/// pack takes several (GEN-10). The order puts the most arguments last.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
struct Application {
    /// How many arguments the application has.
    count: usize,
    /// The module of the declaration, and its place in it.
    declared: (usize, usize),
    slot: usize,
    start: usize,
    end: usize,
    /// What is known of all its arguments.
    given: Given,
}

/// What each parameter of a declaration is given.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
struct Given {
    /// How many arguments it takes.
    widths: Vec<usize>,
    /// The integer it is, where that is known: `Ts[k]` selects by it (GEN-17).
    integers: Vec<Option<i64>>,
    /// Whether a pack has yet to be expanded among the arguments. How many
    /// entries a pack here holds, and which, is then not known.
    open: bool,
}

/// One argument of an application.
#[derive(Clone, Copy)]
struct Entry {
    /// The integer it is, where that is known.
    integer: Option<i64>,
    /// Whether it is of a pack yet to be expanded, which can give any number
    /// of arguments (GEN-10).
    open: bool,
}

impl Given {
    /// What parameters that take `widths` of `entries` are given.
    fn new(widths: Vec<usize>, entries: &[Entry]) -> Self {
        let mut start = 0;
        let own = widths.iter().map(|&width| {
            let first = entries.get(start).and_then(|entry| entry.integer);
            start += width;
            first.filter(|_| width == 1)
        });
        let integers = own.collect();
        Self {
            widths,
            integers,
            open: entries.iter().any(|entry| entry.open),
        }
    }
}

/// The arguments of an application of `declared` at `places`, by the
/// parameters that take them.
fn applied(
    declared: (usize, usize),
    given: &Given,
    places: std::ops::Range<usize>,
) -> Vec<Application> {
    let mut before = 0;
    let mut found = Vec::new();
    for (slot, &width) in given.widths.iter().enumerate() {
        let start = places.start.max(before);
        let end = places.end.min(before + width);
        if start < end {
            found.push(Application {
                count: given.widths.iter().sum(),
                declared,
                slot,
                start: start - before,
                end: end - before,
                given: given.clone(),
            });
        }
        before += width;
    }
    found
}

/// GEN-10c: which of `count` parameters, the pack among them at `pack`, can
/// take the entry at `index` of `entries`, some of which are open: such an
/// entry stands for any number of arguments, none among them.
fn takers(count: usize, pack: Option<usize>, entries: &[Entry], index: usize) -> Vec<usize> {
    let Some(entry) = entries.get(index) else {
        return Vec::new();
    };
    let (before, after) = (&entries[..index], &entries[index + 1..]);
    // The fewest arguments on a side, and whether that is how many there are.
    let side = |side: &[Entry]| {
        let fewest = side.iter().filter(|entry| !entry.open).count();
        (fewest, !entry.open && fewest == side.len())
    };
    let ((front, front_known), (back, back_known)) = (side(before), side(after));
    let (leading, trailing) = match pack {
        Some(pack) => (pack, count - 1 - pack),
        None => (count, count),
    };
    let slots = if front_known && front < leading {
        front..front + 1
    } else if back_known && back < trailing {
        (count - 1 - back)..(count - back)
    } else {
        front.min(leading)..count.saturating_sub(back.min(trailing))
    };
    slots.collect()
}

/// The integer that a generic argument is, if it is a known one.
fn integer_of(argument: &Argument) -> Option<i64> {
    match argument {
        Argument::Constant(constant) => match constant.value {
            ConstantValue::Int(value) => Some(value),
            _ => None,
        },
        _ => None,
    }
}

/// Whether `binder` declares a type pack, `...Ts` (GEN-10).
fn is_type_pack(binder: &crate::body::terms::Binder) -> bool {
    binder.policy == crate::body::Policy::GenericPack
}

/// Whether a part of `ty` names the parts of its key (TYPE-25).
fn holds_key_parts(ty: &Type) -> bool {
    ty.any_part(&|part| matches!(part, Type::Keyed(..)), &|_| false)
}

impl Program {
    /// UNIT-1: an owner's file header identifies its assembled module,
    /// including when a constant leads a reader across module boundaries.
    pub fn module_of(&self, owner: OwnerId) -> Option<&Module> {
        let header = self.body_tree.owner(owner).key.file as usize;
        self.modules.get(self.module_by_header[header]?)
    }

    /// UNIT-10: the name written by a reference, specialization,
    /// construction or selection. The latter three own a callee reference.
    pub fn binding_of(&self, owner: OwnerId, used: Use) -> Option<&Binding> {
        let key = reference_key(&self.body_tree, owner, used);
        self.module_of(owner)?.bindings.get(&key)
    }

    /// GEN-14: whether the comparison at `used` is an application that the
    /// resolver has rejected as malformed.
    pub fn is_rejected_application(&self, owner: OwnerId, used: Use) -> bool {
        self.module_of(owner).is_some_and(|module| {
            let binding = |used| module.binding_of(owner, used);
            let term = used.term;
            let (store, modules) = (&self.body_tree, &self.modules);
            crate::resolve::malformed_application(store, modules, binding, owner, term).is_some()
        })
    }

    /// TYPE-25.8: use the same argument identity for written types,
    /// inferred constructors and forwarded specializations.
    pub fn normalize_key_arguments(
        &self,
        module: usize,
        declaration: usize,
        arguments: &mut [Argument],
        widths: Option<&[usize]>,
    ) {
        if !arguments
            .iter()
            .any(|argument| matches!(argument, Argument::Type(ty) if holds_key_parts(ty)))
        {
            return;
        }
        let declared = (module, declaration);
        let entries = self.entries(arguments);
        for (index, argument) in arguments.iter_mut().enumerate() {
            if let Argument::Type(ty) = argument
                && holds_key_parts(ty)
                && !self.any_in_key(self.taken(declared, &entries, index..index + 1, widths))
            {
                *ty = ty.without_key_parts();
            }
        }
    }

    /// TYPE-25.8: whether the argument at `index`, of the `arguments` of an
    /// application, stands in a key of the declaration that takes it.
    pub fn argument_in_key(
        &self,
        declared: (usize, usize),
        (index, arguments): (usize, &[Argument]),
        widths: Option<&[usize]>,
    ) -> bool {
        let entries = self.entries(arguments);
        self.any_in_key(self.taken(declared, &entries, index..index + 1, widths))
    }

    /// What is known of each of `arguments`.
    fn entries(&self, arguments: &[Argument]) -> Vec<Entry> {
        let entry = |argument| Entry {
            integer: integer_of(argument),
            open: matches!(argument, Argument::Type(ty) if self.is_unexpanded(ty)),
        };
        arguments.iter().map(entry).collect()
    }

    /// Whether `ty`, among type arguments, stands for the entries of a pack:
    /// `...list<Ts>`, or `...Ts`, which is held as the pack's parameter.
    fn is_unexpanded(&self, ty: &Type) -> bool {
        match ty {
            Type::Expansion { .. } => true,
            Type::Parameter { at, .. } => self.modules.iter().any(|module| {
                module.declarations.iter().any(|declared| {
                    module.files[declared.file].file == at.file
                        && declared.owner.is_some_and(|owner| {
                            let generics = &self.body_tree.owner(owner).declaration.generics;
                            generics.iter().any(|binder| {
                                is_type_pack(binder)
                                    && (binder.parameter_name())
                                        .is_some_and(|name| name.span == at.span)
                            })
                        })
                })
            }),
            _ => false,
        }
    }

    /// The applications of `declared` to `entries` that take those at
    /// `places`. GEN-10d: `widths`, an inferred split, names the parameter of
    /// each argument.
    fn taken(
        &self,
        declared: (usize, usize),
        entries: &[Entry],
        places: std::ops::Range<usize>,
        widths: Option<&[usize]>,
    ) -> Vec<Application> {
        if let Some(widths) = widths {
            return applied(declared, &Given::new(widths.to_vec(), entries), places);
        }
        let Some(owner) = self.modules[declared.0].declarations[declared.1].owner else {
            return Vec::new();
        };
        let generics = &self.body_tree.owner(owner).declaration.generics;
        let pack = generics.iter().position(is_type_pack);
        // GEN-10c: a pack takes the arguments that the others leave.
        let mut widths = vec![1; generics.len()];
        if let Some(pack) = pack {
            widths[pack] = (entries.len() + 1).saturating_sub(generics.len());
        }
        let mut given = Given::new(widths, entries);
        if !given.open {
            return applied(declared, &given, places);
        }
        // Until each pack is expanded, only an argument with none before it,
        // or none after it, has a known place.
        if let Some(pack) = pack {
            given.widths[pack] = given.widths[pack].max(1);
        }
        given.integers = vec![None; generics.len()];
        for (index, entry) in entries.iter().enumerate() {
            if entry.integer.is_some()
                && let [slot] = takers(generics.len(), pack, entries, index).as_slice()
            {
                given.integers[*slot] = entry.integer;
            }
        }
        // The entries at `places` are of one argument.
        takers(generics.len(), pack, entries, places.start)
            .into_iter()
            .map(|slot| Application {
                count: given.widths.iter().sum(),
                declared,
                slot,
                start: 0,
                end: given.widths[slot],
                given: given.clone(),
            })
            .collect()
    }

    /// TYPE-25.8: a service instance uses the same binder rule for a
    /// separately stored type pack as for its fixed arguments.
    pub fn normalize_service_arguments(
        &self,
        declared: (usize, usize),
        arguments: &mut [Argument],
        packs: &mut [crate::hir::TypePackArgument],
    ) {
        // A pack's own argument is a placeholder: its types are in `packs`.
        let mut widths = vec![1; arguments.len()];
        for pack in packs.iter() {
            if let Some(width) = widths.get_mut(pack.parameter) {
                *width = pack.types.len();
            }
        }
        let given = Given {
            widths,
            integers: arguments.iter().map(integer_of).collect(),
            open: packs.iter().any(|pack| {
                pack.forwarded_from.is_some() || pack.types.iter().any(|ty| self.is_unexpanded(ty))
            }),
        };
        let normalize = |ty: &mut Type, slot, offset| {
            if holds_key_parts(ty)
                && !self.any_in_key([Application {
                    count: given.widths.iter().sum(),
                    declared,
                    slot,
                    start: offset,
                    end: offset + 1,
                    given: given.clone(),
                }])
            {
                *ty = ty.without_key_parts();
            }
        };
        for (slot, argument) in arguments.iter_mut().enumerate() {
            if let Argument::Type(ty) = argument {
                normalize(ty, slot, 0);
            }
        }
        for pack in packs {
            for (offset, ty) in pack.types.iter_mut().enumerate() {
                normalize(ty, pack.parameter, offset);
            }
        }
    }

    /// TYPE-25.8: follow arguments through field and base types until one
    /// reaches a key position. An explicit selector overrides the binder.
    /// Use the resolved body because field tables may still be incomplete.
    fn any_in_key(&self, applications: impl IntoIterator<Item = Application>) -> bool {
        // The widest goes first: a declaration that applies itself to an ever
        // longer pack then comes straight to the bound below, with no more
        // waiting than each step on the way there adds.
        let mut pending: BinaryHeap<_> = applications.into_iter().collect();
        let mut seen = HashSet::new();
        while let Some(application) = pending.pop() {
            // GEN-13: no type has as many arguments, and what would is
            // reported where it is made. Its keys are not dropped here.
            if application.count > crate::WEIGHT {
                return true;
            }
            if !seen.insert(application.clone()) {
                continue;
            }
            let (module, declaration) = application.declared;
            let Some(owner) = self.modules[module].declarations[declaration].owner else {
                continue;
            };
            let body = self.body_tree.owner(owner);
            for (root, used) in &body.roots {
                if !matches!(
                    root,
                    Slot::MemberType(_) | Slot::Base(_) | Slot::ParamType(_) | Slot::Result
                ) {
                    continue;
                }
                for reference in walk::references(body, *used) {
                    if self.named_parameter(owner, reference) != Some(application.slot) {
                        continue;
                    }
                    let mut child = reference.term;
                    // Whether each entry of an expansion around this has the
                    // same of the pack: all, `...tuple<...Ts>`, or `Ts[k]`.
                    let mut whole = false;
                    while let Some((parent, edge)) = body.parents.parent(child) {
                        let term = body.term(parent.term);
                        let Term::Apply {
                            head: Head::Primitive(head),
                            inputs,
                        } = term
                        else {
                            break;
                        };
                        match head {
                            Primitive::Type(TypeConstructor::Keyed) => break,
                            Primitive::Type(TypeConstructor::PackMember) => {
                                if !self.selects(owner, &application, term) {
                                    break;
                                }
                                whole = true;
                                child = parent.term;
                            }
                            Primitive::Type(TypeConstructor::Set | TypeConstructor::Dict)
                                if edge == walk::Edge::Input(0) =>
                            {
                                return true;
                            }
                            Primitive::Specialize => {
                                // The callee is input 0.
                                if let walk::Edge::Input(index) = edge
                                    && let Some(argument) = index.checked_sub(1)
                                    && let Some(Binding::Declarations {
                                        module,
                                        declarations,
                                    }) = self.binding_of(owner, parent)
                                {
                                    let targets = declarations.iter().map(|&at| (*module, at));
                                    pending.extend(self.passed_on(
                                        owner,
                                        &application,
                                        &inputs[1..],
                                        (argument, whole),
                                        targets,
                                    ));
                                }
                                break;
                            }
                            _ => {
                                whole |= matches!(edge, walk::Edge::Input(index)
                                    if inputs[index].is_expansion());
                                child = parent.term;
                            }
                        }
                    }
                }
            }
        }
        false
    }

    /// GEN-17: whether `member`, a `Ts[k]` written in the body of `owner`, can
    /// be one of the entries that `application` follows. It can be any where
    /// `k` is not known, and until each pack given is expanded.
    fn selects(&self, owner: OwnerId, application: &Application, member: &Term) -> bool {
        if application.given.open {
            return true;
        }
        let key = member.operand(Operand::Key);
        let Some(index) =
            key.and_then(|key| self.known_integer(owner, key.value, &application.given))
        else {
            return true;
        };
        let width = application.given.widths.get(application.slot).copied();
        crate::hir::resolve_index(index, width.unwrap_or_default())
            .is_some_and(|at| (application.start..application.end).contains(&at))
    }

    /// The integer that `used`, in the body of `owner`, is by its form alone:
    /// one written out, a parameter that is `given` one, a constant whose value
    /// is so, or the minus of one. The evaluator reads each of these by the
    /// same rules of [`walk`]. It needs types, which may still be incomplete
    /// here, so what it alone works out is not known.
    fn known_integer(&self, owner: OwnerId, used: Use, given: &Given) -> Option<i64> {
        let (mut owner, mut used, mut given) = (owner, used, Some(given));
        let mut minuses = 0;
        let mut constants = HashSet::new();
        let value = loop {
            let body = self.body_tree.owner(owner);
            if let Some(operand) = walk::negated(body, used) {
                if walk::is_least_magnitude(body, operand) {
                    break i64::MIN;
                }
                minuses += 1;
                used = operand;
                continue;
            }
            used = walk::own(body, used);
            match body.term(used.term) {
                Term::Atom(atom) => break walk::integer(atom)?,
                Term::Ref(_) => {}
                _ => return None,
            }
            if let Some(slot) = self.named_parameter(owner, used) {
                break (*given?.integers.get(slot)?)?;
            }
            let Some(Binding::Declarations {
                module,
                declarations,
            }) = self.binding_of(owner, used)
            else {
                return None;
            };
            let &[declaration] = declarations.as_slice() else {
                return None;
            };
            let declared = &self.modules[*module].declarations[declaration];
            // A constant that comes back to itself is rejected.
            if declared.kind != DeclarationKind::Constant
                || !constants.insert((*module, declaration))
            {
                return None;
            }
            owner = declared.owner?;
            let roots = &self.body_tree.owner(owner).roots;
            used = roots.iter().find(|(slot, _)| *slot == Slot::Value)?.1;
            given = None;
        };
        match minuses {
            0 => Some(value),
            // NUM-2: the negation of the least `i64` is no `i64`.
            _ if value == i64::MIN => None,
            _ if minuses % 2 == 0 => Some(value),
            _ => Some(-value),
        }
    }

    /// The generic parameter of `owner` that `reference` in its body names.
    fn named_parameter(&self, owner: OwnerId, reference: Use) -> Option<usize> {
        let Some(Binding::Local { at, .. }) = self.binding_of(owner, reference) else {
            return None;
        };
        let generics = &self.body_tree.owner(owner).declaration.generics;
        generics
            .iter()
            .position(|binder| (binder.parameter_name()).is_some_and(|name| name.span == at.span))
    }

    /// GEN-10: the applications of `targets` to `inputs`, written in the body
    /// of `owner`, that take the entries which `application` follows.
    /// `inputs[argument]` names their parameter. `whole` says that each entry
    /// of an expansion there has the same of the pack. An expansion, `...Ts`,
    /// gives one argument for each entry of its pack.
    fn passed_on(
        &self,
        owner: OwnerId,
        application: &Application,
        inputs: &[Input],
        (argument, whole): (usize, bool),
        targets: impl Iterator<Item = (usize, usize)>,
    ) -> Vec<Application> {
        let body = self.body_tree.owner(owner);
        let generics = &body.declaration.generics;
        // The pack that an expansion is of (GEN-30).
        let expanded = |input: &Input| {
            walk::pattern_pack(body, input.value, |used| {
                self.named_parameter(owner, used)
                    .filter(|slot| is_type_pack(&generics[*slot]))
            })
        };
        let width = |input: &Input| {
            if !input.is_expansion() {
                return 1;
            }
            expanded(input)
                .and_then(|slot| application.given.widths.get(slot).copied())
                .unwrap_or(1)
        };
        // A pack given many times over soon counts past any number.
        let sum = |inputs: &[Input]| inputs.iter().map(width).fold(0, usize::saturating_add);
        let count = sum(inputs);
        let before = sum(&inputs[..argument]);
        let input = &inputs[argument];
        let within = if !whole && input.is_expansion() && expanded(input) == Some(application.slot)
        {
            application.start..application.end
        } else {
            // A plain parameter in the pattern stands in every entry, and so
            // does what the pattern gives the same in each.
            0..width(input)
        };
        let places = before.saturating_add(within.start)..before.saturating_add(within.end);
        if count > crate::WEIGHT {
            // Past the bound the arguments are not told apart.
            let past = |declared| Application {
                count,
                declared,
                slot: 0,
                start: 0,
                end: 0,
                given: Given::new(Vec::new(), &[]),
            };
            return targets.map(past).collect();
        }
        let entries: Vec<_> = (inputs.iter())
            .flat_map(|input| {
                let entry = if input.is_expansion() {
                    Entry {
                        integer: None,
                        open: application.given.open && expanded(input).is_some(),
                    }
                } else {
                    Entry {
                        integer: self.known_integer(owner, input.value, &application.given),
                        open: false,
                    }
                };
                std::iter::repeat_n(entry, width(input))
            })
            .collect();
        targets
            .flat_map(|declared| self.taken(declared, &entries, places.clone(), None))
            .collect()
    }

    /// GEN-14, TYPE-5: saved ordinary-name lookup reports for a contextual
    /// `Type` argument or bare braced field key.
    pub fn contextual_type_reports_of(&self, owner: OwnerId, used: Use) -> Option<&[Diagnostic]> {
        let key = reference_key(&self.body_tree, owner, used);
        self.module_of(owner)?
            .contextual_type_reports
            .get(&key)
            .map(Vec::as_slice)
    }

    /// UNIT-7: ordinary type lookup reports when a default's bare generic
    /// argument is read as a type.
    pub fn default_type_reports_of(&self, owner: OwnerId, used: Use) -> Option<&[Diagnostic]> {
        let key = reference_key(&self.body_tree, owner, used);
        self.module_of(owner)?
            .default_type_reports
            .get(&key)
            .map(Vec::as_slice)
    }

    /// UNIT-7, GEN-14: deferred readings for a bare generic argument in a
    /// temporal/value pair call inside a default.
    pub fn paired_default_name_of(&self, owner: OwnerId, used: Use) -> Option<&PairedDefaultName> {
        let key = self.body_tree.annotation_key(owner, used);
        self.module_of(owner)?.paired_default_names.get(&key)
    }

    /// GEN-8, CTRL-12: whether `used` is a call generic argument that reads
    /// an enclosing `for` loop's field-name binding.
    pub fn is_field_name_argument(&self, owner: OwnerId, used: Use) -> bool {
        let key = self.body_tree.annotation_key(owner, used);
        self.module_of(owner)
            .is_some_and(|module| module.field_name_arguments.contains(&key))
    }

    /// GEN-17: whether the `for` statement `used` was classified as a pack
    /// key loop by resolution.
    pub fn is_pack_key_loop(&self, owner: OwnerId, used: Use) -> bool {
        let key = self.body_tree.annotation_key(owner, used);
        self.module_of(owner)
            .is_some_and(|module| module.pack_key_loops.contains(&key))
    }

    /// UNIT-12: the callable hidden by the local binding that `used` resolves
    /// to. Looks up the retained binder `Site` directly by `TermKey` and
    /// disambiguates multi-binder sites (such as `for k, v in d`) by name.
    pub fn hidden_callable_of(&self, owner: OwnerId, used: Use) -> Option<Location> {
        let module = self.module_of(owner)?;
        if module.hidden_callable_sites.is_empty() {
            return None;
        }
        let body = self.body_tree.owner(owner);
        let reference = reference_use(body, used);
        let key = TermKey::new(owner, reference.term);
        let site = module.hidden_callable_sites.get(&key)?;
        let entries = module.hidden_callables.get(site)?;
        let name = walk::name(body, reference)?;
        entries
            .iter()
            .find(|(bound, _, _)| **bound == *name.text)
            .map(|(_, _, hidden)| *hidden)
    }

    /// UNIT-12: a consumable copy of `module`'s hidden-callable bindings with
    /// one-time O(1) site indexes for single-owner bodies and the shared store
    /// body, or `None` when none exist.
    pub(crate) fn hidden_callables_for(&self, module: usize) -> Option<HiddenCallables> {
        let unit = &self.modules[module];
        let hidden = &unit.hidden_callables;
        if hidden.is_empty() {
            return None;
        }
        let store_owners: HashSet<OwnerId> =
            unit.store.iter().map(|statement| statement.owner).collect();
        let mut binder_sites = HashMap::with_capacity(hidden.len());
        let mut store_sites = HashMap::new();
        for (&site, entries) in hidden {
            if store_owners.contains(&site.owner) {
                let file =
                    self.body_tree.files[self.body_tree.owner(site.owner).key.file as usize].file;
                for (_, span, _) in entries {
                    store_sites.insert((file, *span), site);
                }
            } else {
                for (_, span, _) in entries {
                    binder_sites.insert((site.owner, *span), site);
                }
            }
        }
        Some(HiddenCallables {
            by_site: hidden.clone(),
            binder_sites,
            store_sites,
        })
    }

    /// The core term at `at` in `owner` (or its nested owners), skipping
    /// equal-span wrappers that carry no term of their own.
    pub fn term_key_at(&self, owner: OwnerId, at: Location) -> Option<TermKey> {
        let store = &self.body_tree;
        let body = store.owner(owner);
        if store.files[body.key.file as usize].file != at.file {
            return None;
        }
        body.sites.all_at(at.span).find_map(|site| {
            let used = store.owner(site.owner).use_at(site.origin)?;
            Some(store.annotation_key(site.owner, used))
        })
    }

    /// FN-1, TIME-12: publish the const demands and store facts from the same
    /// analysis, clearing the cached owner index for runtime store keys.
    pub fn set_const_demands(
        &mut self,
        demands: Demands,
        runtime_store_keys: HashSet<TermKey>,
        generic_store_bodies: HashSet<(usize, usize)>,
        generic_payload_bodies: HashSet<(usize, usize)>,
        changing_store_slots: ChangingSlots,
    ) {
        self.const_demands = demands;
        self.runtime_store_keys = runtime_store_keys;
        self.runtime_store_key_owners = std::sync::OnceLock::new();
        self.generic_store_bodies = generic_store_bodies;
        self.generic_payload_bodies = generic_payload_bodies;
        self.changing_store_slots = changing_store_slots;
    }

    /// TIME-12: whether the store key expression at `at` (inside `owner`, when
    /// known) is left to execution. HIR-only queries (`owner == None`) locate
    /// the containing owner in O(log K) via the lazily indexed owner spans.
    pub fn is_runtime_store_key_in(&self, owner: Option<OwnerId>, at: Location) -> bool {
        if self.runtime_store_keys.is_empty() {
            return false;
        }
        if let Some(owner) = owner {
            return self
                .term_key_at(owner, at)
                .is_some_and(|key| self.runtime_store_keys.contains(&key));
        }
        let index = self.runtime_store_key_owners.get_or_init(|| {
            let store = &self.body_tree;
            let unique_owners: HashSet<OwnerId> = self
                .runtime_store_keys
                .iter()
                .map(|key| key.owner())
                .collect();
            let mut by_file: HashMap<FileId, Vec<OwnerSpan>> = HashMap::new();
            for owner in unique_owners {
                let body = store.owner(owner);
                let file = store.files[body.key.file as usize].file;
                let span = body.span();
                by_file.entry(file).or_default().push(OwnerSpan {
                    span,
                    max_end: span.end,
                    owner,
                });
            }
            for owners in by_file.values_mut() {
                owners.sort_by_key(|entry| (entry.span.start, std::cmp::Reverse(entry.span.end)));
                let mut running_max = 0u32;
                for entry in owners.iter_mut() {
                    running_max = running_max.max(entry.span.end);
                    entry.max_end = running_max;
                }
            }
            by_file
        });
        let Some(owners) = index.get(&at.file) else {
            return false;
        };
        let pos = owners.partition_point(|entry| entry.span.start <= at.span.start);
        for entry in owners[..pos].iter().rev() {
            if entry.max_end < at.span.end {
                break;
            }
            if entry.span.end >= at.span.end
                && self
                    .term_key_at(entry.owner, at)
                    .is_some_and(|key| self.runtime_store_keys.contains(&key))
            {
                return true;
            }
        }
        false
    }

    /// TIME-12: whether the store key expression at `at` is left to execution
    /// (for HIR-only callers without an owner handle).
    pub fn is_runtime_store_key(&self, at: Location) -> bool {
        self.is_runtime_store_key_in(None, at)
    }

    /// FMT-3: remember where a trial or memoised read began.
    pub fn pattern_mark(&self) -> usize {
        self.unplanned_module_patterns.borrow().len()
    }

    /// FMT-3: discard only the pending patterns recorded by this trial.
    pub fn restore_patterns(&self, mark: usize) {
        self.unplanned_module_patterns.borrow_mut().truncate(mark);
    }

    /// FMT-3: keep a memoised reading's deferred calls with its HIR.
    pub fn patterns_since(&self, mark: usize) -> Box<[(PatternKey, PendingPattern)]> {
        self.unplanned_module_patterns.borrow()[mark..].into()
    }

    /// FMT-3: publish the deferred calls of a fresh or reused reading.
    pub fn record_patterns(&self, reads: impl IntoIterator<Item = (PatternKey, PendingPattern)>) {
        self.unplanned_module_patterns.borrow_mut().extend(reads);
    }

    /// FMT-3: index the surviving reads once, before revisiting typed calls.
    pub fn take_unplanned_module_patterns(&mut self) -> HashMap<PatternKey, PendingPattern> {
        let mut pending = HashMap::new();
        for (key, read) in std::mem::take(self.unplanned_module_patterns.get_mut()) {
            // Repeated reads of the same fitted arguments must agree on
            // their sites. Keep the original phase for the retry (FMT-9).
            pending
                .entry(key)
                .and_modify(|first: &mut PendingPattern| {
                    debug_assert_eq!(first.sites, read.sites);
                })
                .or_insert(read);
        }
        pending
    }

    /// CTRL-16: source diagnostics deferred to a pack-membership branch.
    pub fn pack_branch_reports_of(&self, owner: OwnerId, used: Use) -> Option<&[Diagnostic]> {
        let origin = walk::own(self.body_tree.owner(owner), used).at;
        self.pack_branch_reports
            .get(&Site { owner, origin })
            .map(Vec::as_slice)
    }

    /// CTRL-16: attach a deferred source diagnostic to its innermost pack branch.
    pub fn record_pack_branch_report(&mut self, site: Site, report: Diagnostic) {
        self.pack_branch_reports
            .entry(site)
            .or_default()
            .push(report);
    }

    /// TYPE-1: whether a generic declaration has inferred key expressions to
    /// recheck in its instances.
    pub fn has_inferred_key_exprs(&self, declaration: (usize, usize)) -> bool {
        self.inferred_key_exprs.contains_key(&declaration)
    }

    /// TYPE-1: inferred key expression terms recorded for `declaration`.
    pub fn inferred_key_exprs_of(&self, declaration: (usize, usize)) -> Option<&[TermKey]> {
        self.inferred_key_exprs.get(&declaration).map(Vec::as_slice)
    }

    /// TYPE-1: publish inferred key expression terms collected during typing.
    pub fn extend_inferred_key_exprs(&mut self, entries: HashMap<(usize, usize), Vec<TermKey>>) {
        self.inferred_key_exprs.extend(entries);
    }

    /// The type recorded by the written-type pass, before projection.
    pub fn written_of(&self, owner: OwnerId, used: Use) -> Option<&WrittenType> {
        #[cfg(any(test, feature = "test_hooks"))]
        LEXICAL_LOOKUPS.set(LEXICAL_LOOKUPS.get() + 1);
        let key = self.body_tree.annotation_key(owner, used);
        let module = self.module_of(owner)?;
        module
            .annotation_slots
            .get(&key)
            .map(|&slot| module.annotation(slot))
    }
}

impl BodyStore {
    /// Membership in a written subtree by owner and preorder, even for
    /// a recovered or empty use sharing a neighbour's span.
    pub fn contains_term(&self, root: Site, key: TermKey) -> bool {
        self.contains_site(root, self.term_site(key))
    }

    /// [`Self::contains_term`] for a written occurrence: whether `site`
    /// is in the subtree written at `root`, by owner and preorder (#1649).
    pub fn contains_site(&self, root: Site, site: Site) -> bool {
        site.owner == root.owner && self.subtree(root).contains(&self.origin(site).source_order)
    }

    /// The preorder positions of the subtree written at `root`. A
    /// missing or generated node has none (`written_node_count`).
    pub fn subtree(&self, root: Site) -> std::ops::Range<u32> {
        let root = self.origin(root);
        root.source_order..root.source_order.saturating_add(root.written_node_count)
    }

    /// The site a term was made at, where its membership is decided.
    pub fn term_site(&self, key: TermKey) -> Site {
        Site {
            owner: key.owner(),
            origin: self.owner(key.owner()).term_site(key.term()),
        }
    }

    /// A wrapper shares the enclosed term's annotation (EXPR-1, ERR-9).
    pub fn annotation_key(&self, owner: OwnerId, used: Use) -> TermKey {
        TermKey::new(owner, walk::own(self.owner(owner), used).term)
    }
}

impl Module {
    /// UNIT-10: references in the same order as the resolver's output.
    pub fn resolved_names(
        &self,
    ) -> impl Iterator<Item = (OwnerId, Option<crate::body::TermId>, &crate::NameUse)> {
        self.references
            .iter()
            .zip(&self.uses)
            .map(|(&(owner, term), record)| (owner, term, record))
    }

    /// UNIT-10: one published name in the owner's resolution order.
    pub fn resolved_name(&self, slot: usize) -> &crate::NameUse {
        &self.uses[slot]
    }

    /// Types in publication order.
    pub fn annotations(&self) -> impl Iterator<Item = &WrittenType> {
        self.written.iter()
    }

    /// GEN-17a: normalize annotation types without changing their sites or slots.
    pub fn annotation_types_mut(&mut self) -> impl Iterator<Item = &mut crate::Type> {
        self.written.iter_mut().map(|record| &mut record.ty)
    }

    /// The types in publication order, each with where it is written.
    pub fn keyed_annotations(&self) -> impl Iterator<Item = (crate::body::TermKey, &WrittenType)> {
        self.annotation_keys.iter().copied().zip(&self.written)
    }

    /// A published annotation by its stable slot.
    pub fn annotation(&self, slot: usize) -> &WrittenType {
        &self.written[slot]
    }

    /// GEN-8: an application by its stable slot.
    pub fn application(&self, slot: usize) -> &crate::CallArguments {
        &self.call_arguments[slot]
    }

    /// GEN-8: applications and their terms in reading order.
    pub fn applications(&self) -> impl Iterator<Item = (TermKey, &crate::CallArguments)> {
        self.application_keys
            .iter()
            .copied()
            .zip(&self.call_arguments)
    }

    /// GEN-8, GEN-17a: normalize generic arguments while preserving their
    /// locations and the order of applications.
    pub fn application_arguments_mut(&mut self) -> impl Iterator<Item = &mut Argument> {
        self.call_arguments
            .iter_mut()
            .flat_map(|call| &mut call.arguments)
            .map(|(_, argument)| argument)
    }

    /// TYPE-18: replace only the type, keeping its original site and order.
    pub fn resolve_annotation(&mut self, slot: usize, ty: crate::Type) {
        self.written[slot].ty = ty;
    }

    /// UNIT-7: whether the module recorded any deferred paired-default names.
    pub fn has_paired_default_names(&self) -> bool {
        !self.paired_default_names.is_empty()
    }

    /// UNIT-7: paired-default name terms written inside `root`.
    pub fn paired_default_names_in(&self, store: &BodyStore, root: Site) -> Vec<TermKey> {
        self.paired_default_names
            .keys()
            .copied()
            .filter(|&key| store.contains_term(root, key))
            .collect()
    }

    /// UNIT-7: whether `report` is one of the deferred diagnostics stored for
    /// a paired-default name in this module.
    pub fn is_paired_default_report(&self, report: &Diagnostic) -> bool {
        self.paired_default_names.values().any(|readings| {
            readings.type_errors.contains(report) || readings.value_error == *report
        })
    }

    /// GEN-8, CTRL-12: whether the module recorded any field-name generic arguments.
    pub fn has_field_name_arguments(&self) -> bool {
        !self.field_name_arguments.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use hgl_source::Span;

    use crate::body::{BodyStore, OriginId, OwnerId, Site, walk};

    /// The term sites of each owner, with its index.
    fn owners(store: &BodyStore) -> impl Iterator<Item = (OwnerId, HashSet<OriginId>)> + '_ {
        store.owners.iter().enumerate().map(|(index, body)| {
            let id = OwnerId(index as u32);
            (id, body.term_sites.iter().copied().collect())
        })
    }

    /// Within two bytes of each other, or overlapping: a neighbour.
    fn adjacent(a: Span, b: Span) -> bool {
        a.start <= b.end.saturating_add(2) && b.start <= a.end.saturating_add(2)
    }

    /// #1649: membership by owner and preorder. Whatever the term edges
    /// reach from a use is in its subtree. A missing child, whose span is
    /// empty, and a recovered wrapper, which shares the span of what it
    /// wraps, are in exactly the subtrees that reach them: a neighbour
    /// holds neither. The subtree also holds what no edge reaches, such
    /// as a switch case's pattern, so a written site is checked one way.
    #[test]
    fn membership_by_preorder_is_what_the_term_edges_reach() {
        let texts = [
            include_str!("body/goldens/recovery.hgl"),
            include_str!("body/goldens/expressions.hgl"),
            include_str!("body/goldens/statements.hgl"),
            "module demo\nconst fn g(rows: list<i64>) -> list<i64> => [for item in rows: ]\n",
            "module demo\nconst fn g(a: i64) -> bool => a <\n",
        ];
        let (mut pairs, mut missing, mut recovered) = (0, 0, 0);
        for text in texts {
            let store = crate::body::test_inputs::store(text);
            for (owner, sites) in owners(&store) {
                let body = store.owner(owner);
                for &root in &sites {
                    // GEN-14: a comparison trial's terms reach the
                    // undecided constructor that holds the trial.
                    let Some(used) = body.use_at(root) else {
                        continue;
                    };
                    if !body.origin(root).written || body.comparison_origin(root) {
                        continue;
                    }
                    let reached: HashSet<OriginId> = walk::reached(body, [used])
                        .iter()
                        .map(|reached| body.term_site(reached.term))
                        .collect();
                    let outer = body.origin(root).span;
                    for &site in &sites {
                        let inside = store.contains_site(
                            Site {
                                owner,
                                origin: root,
                            },
                            Site {
                                owner,
                                origin: site,
                            },
                        );
                        let origin = body.origin(site);
                        pairs += 1;
                        if origin.written {
                            assert!(
                                inside || !reached.contains(&site),
                                "{root:?} reaches {site:?} outside its subtree in\n{text}"
                            );
                            continue;
                        }
                        assert_eq!(
                            inside,
                            reached.contains(&site),
                            "{root:?} and synthetic {site:?} in\n{text}"
                        );
                        // A neighbour outside: an empty span is a missing
                        // child, any other a recovered wrapper.
                        if !inside && root != site && adjacent(outer, origin.span) {
                            if origin.span.is_empty() {
                                missing += 1;
                            } else {
                                recovered += 1;
                            }
                        }
                    }
                }
            }
        }
        assert!(
            pairs > 0 && missing > 0 && recovered > 0,
            "{pairs} {missing} {recovered}"
        );
    }

    /// #1649: a runnable example is an owner of its own, written inside
    /// its declaration's comment, and its preorder starts again. Its
    /// sites are in no subtree of the declaration, though both the
    /// preorder range and the byte span would put them there.
    #[test]
    fn another_owners_site_is_in_no_subtree() {
        let store = crate::body::test_inputs::store(include_str!("body/goldens/documentation.hgl"));
        let mut overlapping = 0;
        for (owner, sites) in owners(&store) {
            let body = store.owner(owner);
            for &root in sites.iter().filter(|&&root| body.origin(root).written) {
                let root = Site {
                    owner,
                    origin: root,
                };
                let (range, outer) = (store.subtree(root), store.origin(root).span);
                for (other, others) in owners(&store).filter(|(other, _)| *other != owner) {
                    for &site in &others {
                        let site = Site {
                            owner: other,
                            origin: site,
                        };
                        let origin = store.origin(site);
                        if range.contains(&origin.source_order)
                            && outer.start <= origin.span.start
                            && origin.span.end <= outer.end
                        {
                            overlapping += 1;
                        }
                        assert!(!store.contains_site(root, site), "{root:?} {site:?}");
                    }
                }
            }
        }
        assert!(overlapping > 0, "an example lies in its declaration's span");
    }
}
