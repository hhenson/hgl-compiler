//! Key membership and quantifiers over `arg_keys(Ts)` (GEN-17c, GEN-10a). Part of
//! the `requires` checks ([`super`]): what is known of the keys of a pack
//! that holds a pack of the caller's, by its bounds and by what the
//! caller's own `requires` states (GEN-7c, GEN-10).

use super::constants::one_of;
use super::tuple_indices::{LiteralReadOutcome, outside_literal_read};
use super::{
    ConstraintKey, PackScope, conjoined_terms, field_types, field_view, guaranteed_member,
    named_subject, pack_view,
};
use crate::body::operators::{BinaryOperator, UnaryOperator};
use crate::body::terms::{CollectionMode, CoreName, Head, Operand, Predicate, Term};
use crate::body::{OriginId, walk};
use crate::constant::{Constants, OutsideTuple, literal_tuple_reads};
use crate::declared::{mentions, same_type};
use crate::hir::{PackKey, PendingPackKeys, TypePackArgument};
use crate::instance_set::bounded_instance_key;
use crate::program::{Binding, Module, Program};
use crate::types::{
    Argument, Constant, ConstantValue, Detail, GenericParameter, NamedKind, Pack, Signature,
    StructWidths, Type,
};
use crate::values::constants::requirement_tuple_index;
use crate::values::dependent_packs::{names_pack, reads_names};
use crate::values::operands::DeclarationOperands;
use crate::values::operands::SourceOperands;
use crate::values::pack_lengths::{keyed_by_name, pack_lengths};
use crate::values::shared_packs::reflected_widths;
use crate::values::{BOOL, SourceUse, Typer};
use hgl_diagnostics::Location;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

/// What a declaration says of the entries of a type pack of its own.
#[derive(Default)]
pub(super) struct StatedPack {
    /// The fewest types it takes.
    fewest: u64,
    /// The most it takes, where there is a most.
    most: Option<u64>,
    /// Whether an entry may be under a name.
    named: bool,
    /// Each constant key the `requires` states, and whether it has it.
    keys: Vec<(PackKey, bool)>,
}

impl StatedPack {
    /// A name is excluded explicitly or by a complete list of other keys.
    fn excludes_name(&self) -> impl Fn(&str) -> bool + '_ {
        let complete = self
            .most
            .is_some_and(|most| present(&self.keys).count() as u64 >= most);
        move |name| {
            self.keys
                .iter()
                .find_map(|(key, has)| {
                    matches!(key, PackKey::Name(key) if key == name).then_some(!*has)
                })
                .unwrap_or(complete)
        }
    }

    /// The fewest types an instance gives it, and the most.
    pub(super) fn lengths(&self) -> (u64, Option<u64>) {
        (self.fewest, self.most)
    }

    /// GEN-10a: keep the stated keys while trying one admitted length.
    pub(super) fn at_length(self, length: u64) -> Self {
        Self {
            fewest: length,
            most: Some(length),
            ..self
        }
    }

    /// GEN-10a: every admitted width is zero.
    pub(super) fn is_empty(&self) -> bool {
        self.most == Some(0)
    }
}

/// GEN-17a: whether a call of `signature` may give the type pack at `pack`
/// entries under names: a named pack takes it, or a function type reads it.
pub(super) fn takes_names(signature: &Signature, pack: Location) -> bool {
    signature.parameters.iter().any(|parameter| {
        parameter.pack == Some(Pack::Named)
            && parameter
                .type_pack(&signature.generics)
                .is_some_and(|index| signature.generics[index].at == pack)
            || reads_names(&parameter.ty, pack)
    })
}

/// The callable that declares the generic parameter at `pack`, with its module.
fn callable_of(program: &Program, pack: Location) -> Option<(&Module, &Signature)> {
    (program.modules.iter()).find_map(|module| {
        module.details.iter().find_map(|detail| match detail {
            Detail::Callable(signature) => (signature.generics.iter())
                .any(|generic| generic.at == pack)
                .then_some((module, signature)),
            _ => None,
        })
    })
}

/// FN-8, condition 3, GEN-17a, condition 3: whether each entry of the type pack
/// at `pack` has a name, as those of an ordinary named pack have. Another use of
/// it, as a tuple's types or a function's inputs, may give an entry a position.
pub(in crate::values) fn only_names(program: &Program, pack: Location) -> bool {
    let Some((module, signature)) = callable_of(program, pack) else {
        return false;
    };
    let mut uses = (signature.parameters.iter()).filter(|one| mentions(&one.ty, &[pack]));
    let ordinary = uses.next().is_some_and(|parameter| {
        parameter.pack == Some(Pack::Named)
            && !module.dependent_packs.contains_key(&parameter.at)
            && (parameter.type_pack(&signature.generics))
                .is_some_and(|slot| signature.generics[slot].at == pack)
    });
    ordinary
        && uses.next().is_none()
        && !(signature.result.as_ref()).is_some_and(|result| mentions(result, &[pack]))
}

/// Whether each key of the caller's pack at `pack` is one of that at `other`.
/// FN-8b: what `args: ...{As for f}` takes are inputs of `f`, so with
/// `f: const fn(...{Ps})` each key of `As` is one of `Ps`. Of several functions
/// that read `Ps` the first names its entries, and `f` has to be that one.
pub(super) fn keys_within(program: &Program, pack: Location, other: Location) -> bool {
    if pack == other {
        return true;
    }
    let Some((module, signature)) = callable_of(program, pack) else {
        return false;
    };
    signature.parameters.iter().any(|parameter| {
        let takes = (parameter.type_pack(&signature.generics))
            .is_some_and(|slot| signature.generics[slot].at == pack);
        let naming = names_pack(signature.parameters.iter().map(|one| &one.ty), other)
            .map(|index| &signature.parameters[index]);
        let dependent = module.dependent_packs.get(&parameter.at);
        takes
            && naming.zip(dependent).is_some_and(|(naming, dependent)| {
                naming.at == dependent.function
                    && !naming.has_default
                    && matches!(&naming.ty, Type::Function(template)
                        if template.ordinary_parameters().next().is_none())
            })
    })
}

/// A key that a quantifier binds to each name in a named pack of the caller's.
/// Which name it is only an instance says (GEN-17a).
#[derive(Clone, Copy)]
pub(super) struct NameKey {
    /// The callee's pack that it is a key of.
    pack: Location,
    /// The caller's pack that has the same keys.
    source: Option<Location>,
    /// Whether it is known to be a `str` ([`only_names`]).
    text: bool,
}

impl NameKey {
    /// The key of a pass over `pack`, that of the callee's at `at`.
    pub(super) fn of(program: &Program, at: Location, pack: &TypePackArgument) -> Self {
        Self {
            pack: at,
            source: pack.key_source,
            text: only_names(program, at),
        }
    }

    /// GEN-17a: the key selects the same entry in another whole
    /// forwarding of its source, even before the name is known.
    pub(super) fn whole_source<'p>(
        &self,
        given: &'p TypePackArgument,
    ) -> Option<(Location, &'p str)> {
        let source = self.source?;
        let [Type::Parameter { at, name }] = given.types.as_slice() else {
            return None;
        };
        (*at == source && given.key_source == Some(source) && given.holds_its_source())
            .then_some((source, name.as_str()))
    }

    /// Whether it is `constant`. GEN-17a, condition 4: a `str` is no `i64`.
    pub(super) fn is(&self, constant: &ConstantValue) -> Option<bool> {
        (self.text && matches!(constant, ConstantValue::Int(_))).then_some(false)
    }

    /// GEN-17c: whether `pack`, the callee's at `at`, has it. `names` is whether
    /// the entries of that pack may be under names.
    pub(super) fn within(
        &self,
        program: &Program,
        (at, pack): (Location, &TypePackArgument),
        names: bool,
    ) -> Option<bool> {
        let same = pack.key_source;
        if at == self.pack
            || (self.source.zip(same)).is_some_and(|(own, other)| keys_within(program, own, other))
        {
            return Some(true);
        }
        let positions = if exact(pack) {
            (pack.keys.iter()).all(|key| matches!(key, PackKey::Position(_)))
        } else {
            !names
        };
        (pack.types.is_empty() || self.text && positions).then_some(false)
    }
}

/// The key of a named pack of the caller's that `operand` names, and where the
/// quantifier binds it.
pub(super) fn name_key(
    operand: &SourceUse,
    keys: &[ConstraintKey<'_>],
) -> Option<(Location, NameKey)> {
    let name = operand.bare_name()?;
    let key = keys.iter().rev().find(|key| key.name == name)?;
    Some((key.at, key.named?))
}

/// What the relation `node` of `left` and `right` comes to where either reads
/// such a key. `None` where neither does, or where it asks for a key of a pack.
/// One key is itself. Another constant may be it or not, where it is of the same
/// type, and what is written with a key is not told.
pub(super) fn name_relation(
    program: &Program,
    node: &SourceUse,
    (left, right): (&SourceUse, &SourceUse),
    keys: &[ConstraintKey<'_>],
    constant: &dyn Fn(&SourceUse) -> Option<ConstantValue>,
) -> Option<Option<bool>> {
    let unnamed: Vec<_> = (keys.iter().filter(|key| key.named.is_some()))
        .map(|key| key.at)
        .collect();
    if unnamed.is_empty() || pack_view(right.clone()).is_some() {
        return None;
    }
    let others: Vec<_> = if right.constraint_set() {
        right.parts().map(|part| part.ungrouped()).collect()
    } else {
        vec![right.clone()]
    };
    let reads = |operand: &SourceUse| reads_key(program, operand, &unnamed);
    if !reads(left) && !others.iter().any(reads) {
        return None;
    }
    let same = |other: &SourceUse| match (name_key(left, keys), name_key(other, keys)) {
        (Some((at, _)), Some((other, _))) => (at == other).then_some(true),
        (Some((_, key)), None) if !reads(other) => key.is(&constant(other)?),
        (None, Some((_, key))) if !reads(left) => key.is(&constant(left)?),
        _ => None,
    };
    let negated = node.predicate() == Some(Predicate::NotEqual);
    Some(one_of(others.iter().map(same)).map(|held| held != negated))
}

/// Where the pack that `name` refers to is declared.
pub(in crate::values) fn declared_at(program: &Program, name: &SourceUse) -> Option<Location> {
    match program.binding_of(name.owner, name.used)? {
        Binding::Local { at, .. } => Some(*at),
        _ => None,
    }
}

/// Whether `ty` holds one of the keys that quantifiers bind at `keys`, `Tag<k>`,
/// other than to name a member with it, `Ps[k]`.
pub(super) fn holds_key(ty: &Type, keys: &[Location]) -> bool {
    ty.any_part_within(
        &|part| matches!(part, Type::Parameter { at, .. } if keys.contains(at)),
        &|constant| constant.value.names_one_of(keys),
        &|part| !matches!(part, Type::PackMember { .. }),
    )
}

/// The same of what `operand` reads.
fn reads_key(program: &Program, operand: &SourceUse, keys: &[Location]) -> bool {
    if let Some(written) = program.written_of(operand.owner, operand.used) {
        return holds_key(&written.ty, keys);
    }
    walk::references(operand.body(), operand.used).any(|name| {
        matches!(program.binding_of(operand.owner, name),
            Some(Binding::Local { at, .. }) if keys.contains(at))
    })
}

/// GEN-17a: whether the keys are settled, even if all types are known.
pub(super) fn exact(pack: &TypePackArgument) -> bool {
    !pack.keys_pending()
        && pack
            .types
            .iter()
            .all(|ty| pack.element_source(ty).0.is_none())
}

/// GEN-17a: only a reflected prefix gives positions before a symbolic
/// suffix. Written arguments still have to bind to the callback (FN-8b).
pub(super) fn reflected_prefix(pack: &TypePackArgument) -> &[PackKey] {
    if pack.reflected.is_some() {
        pack.known_keys()
    } else {
        &[]
    }
}

/// EXPR-7: the first index in the `requires` `condition` that is outside the
/// tuple written before it, with `given` for the generic parameters, and with
/// each key of `packs` that a quantifier over `arg_keys` binds (GEN-10a,
/// GEN-17a). A tuple's index selects a type, so a key counts also where an
/// earlier one settles the quantifier, or another operand settles its pass.
///
/// Each read is tried with the keys that it names alone: another quantifier
/// around it changes its index in no pass, and matters only where it has none.
/// Following each selected element step by step binds only the keys needed at
/// each step, so keys inside unselected elements do not multiply. Reads inside
/// an already empty quantifier are skipped, and each read's key search is
/// bounded by [`crate::limits::Limit::Instances`] (GEN-13). Whether a read has
/// a pass through `field_types` is asked only when a key puts it outside or
/// exhausts the key search.
pub(super) fn outside_tuple_index(
    condition: &SourceUse,
    generics: &[GenericParameter],
    (given, packs): (&[(Location, &Argument)], &[TypePackArgument]),
    constants: (&Program, &Constants),
) -> Option<OutsideIndex> {
    if let Some(found) = requirement_tuple_index(condition, generics, given, constants) {
        return Some(OutsideIndex::Visited(found));
    }
    let program = constants.0;
    // One that names nothing a quantifier binds is judged above.
    let reads: Vec<_> = literal_tuple_reads(program, (condition.owner, condition.used))
        .into_iter()
        .filter_map(|read| {
            let read = condition.to(read);
            let names = names_bound(program, &read, generics);
            (!names.is_empty()).then_some((read, names))
        })
        .collect();
    if reads.is_empty() {
        return None;
    }
    let around = enclosing(reads.iter().map(|(read, _)| read));
    let quantifiers = Quantifiers::of(program, condition, &around, (generics, given, packs));
    let empty = quantifiers.empty_bodies();
    let lookup = |at| quantifiers.keys_of(at);
    let outcomes: Vec<_> = reads
        .iter()
        .filter_map(|(read, names)| {
            if empty.contains(&read.used.at) || !quantifiers.has_keys(names) {
                return None;
            }
            match outside_literal_read(read, generics, given, constants, &lookup) {
                LiteralReadOutcome::Inside => None,
                LiteralReadOutcome::Outside(found) => Some((read, ReadCheck::Outside(found))),
                LiteralReadOutcome::PastLimit(at) => Some((read, ReadCheck::PastLimit(at))),
            }
        })
        .collect();
    if outcomes.is_empty() {
        return None;
    }
    let around = enclosing(outcomes.iter().map(|(read, _)| *read));
    Passes::of(program, &quantifiers, &around).first_of(outcomes)
}

/// Result of checking one literal tuple read against quantifier keys.
enum ReadCheck {
    /// A reachable combination put an index outside its tuple (EXPR-7).
    Outside(OutsideTuple),
    /// GEN-13: checking combinations reached `Limit::Instances` at this index.
    PastLimit(Location),
}

/// An index in a `requires` that the arguments put outside its tuple, or whose
/// check exhausted a GEN-13 bound.
pub(super) enum OutsideIndex {
    /// The quantifiers around it make a pass, which rejects (EXPR-7).
    Visited(OutsideTuple),
    /// GEN-13: whether they make one takes more applications of one struct to
    /// tell than [`Program::most_instances`], or one past the bounds of an
    /// instance's arguments.
    PastLimit(OutsideTuple),
    /// GEN-13: checking the quantifier-key combinations of the tuple index at
    /// this location exceeded [`Program::most_instances`].
    PastKeyLimit(Location),
}

/// Where each name in `read` is declared that is none of `generics`: in a
/// `requires` a quantifier binds it.
fn names_bound(
    program: &Program,
    read: &SourceUse,
    generics: &[GenericParameter],
) -> Vec<Location> {
    let mut names = Vec::new();
    for name in walk::references(read.body(), read.used) {
        if let Some(Binding::Local { at, .. }) = program.binding_of(read.owner, name)
            && !names.contains(at)
            && generics.iter().all(|generic| generic.at != *at)
        {
            names.push(*at);
        }
    }
    names
}

/// The origins of `reads` and of all that they stand in. The walk up from a read
/// ends at a term that an earlier one passed, so each term is visited once.
fn enclosing<'r>(reads: impl Iterator<Item = &'r SourceUse>) -> HashSet<OriginId> {
    let mut visited = HashSet::new();
    let mut found = HashSet::new();
    for read in reads {
        let body = read.body();
        let mut next = Some(read.used.term);
        while let Some(term) = next
            && visited.insert(term)
        {
            found.insert(body.term_site(term));
            next = body.parents.parent(term).map(|(parent, _)| parent.term);
        }
    }
    found
}

/// A declaration's generic parameters, and the argument and the types of each
/// pack that a call or an application gives for them.
type Supplied<'a> = (
    &'a [GenericParameter],
    &'a [(Location, &'a Argument)],
    &'a [TypePackArgument],
);

/// What the name of a quantifier stands for.
enum Domain {
    /// The keys of `arg_keys` that are known (GEN-17a).
    Keys(Vec<Argument>),
    /// The types that `steps` steps from a struct to the type of one of its
    /// fields lead to from `roots` (GEN-10): with none, `roots`. They are not
    /// listed, as there can be exponentially many.
    Types { roots: Rc<[Type]>, steps: usize },
}

impl Domain {
    /// `roots` themselves.
    fn types(roots: impl IntoIterator<Item = Type>) -> Self {
        Self::Types {
            roots: roots.into_iter().collect(),
            steps: 0,
        }
    }

    /// An empty domain, and one that is not known: the instance judges what is
    /// in its body (GEN-7).
    fn none() -> Self {
        Self::types([])
    }
}

/// The quantifiers around the reads of one condition.
#[derive(Default)]
struct Quantifiers {
    /// Each with where its name is declared, an outer one first.
    nodes: Vec<(SourceUse, Location)>,
    /// What each name stands for, by where it is declared.
    domains: HashMap<Location, Domain>,
}

impl Quantifiers {
    /// Those in `condition` that are among `around`, with what a call or an
    /// application gives its generic parameters.
    fn of(
        program: &Program,
        condition: &SourceUse,
        around: &HashSet<OriginId>,
        given: Supplied<'_>,
    ) -> Self {
        let mut found = Self::default();
        // An outer quantifier is written before one in its body, whose
        // domain can name what the outer one binds.
        for node in condition.operations() {
            if node.quantifier().is_none() || !around.contains(&node.used.at) {
                continue;
            }
            let Some(span) = node.quantifier_name().map(|name| name.span) else {
                continue;
            };
            let at = Location::new(node.at().file, span);
            let domain = found.domain_of(program, &node, given);
            found.domains.insert(at, domain);
            found.nodes.push((node, at));
        }
        found
    }

    /// What the quantifier `node` visits.
    fn domain_of(
        &self,
        program: &Program,
        node: &SourceUse,
        (generics, given, packs): Supplied<'_>,
    ) -> Domain {
        let Some(domain) = node.iteration_domain() else {
            return Domain::none();
        };
        if let Some((_, subject)) = field_view(domain.clone()) {
            return self.fields_of(program, &subject, given);
        }
        let Some((view, pack)) = pack_view(domain) else {
            return Domain::none();
        };
        // A program's own `arg_keys` or `types` is no pack view.
        if program.binding_of(view.owner, view.used).is_some() {
            return Domain::none();
        }
        let declared = declared_at(program, &pack);
        let slot = (generics.iter()).position(|generic| Some(generic.at) == declared);
        let Some(pack) = packs.iter().find(|pack| Some(pack.parameter) == slot) else {
            return Domain::none();
        };
        if view.bare_name() == Some("arg_keys") {
            return Domain::Keys(known_keys(pack));
        }
        // A pack of the caller's among the types may be empty.
        let fixed = |ty: &&Type| pack.element_source(ty).0.is_none();
        Domain::types(pack.types.iter().filter(fixed).cloned())
    }

    /// GEN-10: the types of the fields of each type that `subject` stands for:
    /// one that an enclosing quantifier binds, a generic parameter's, or the
    /// struct it names.
    fn fields_of(
        &self,
        program: &Program,
        subject: &SourceUse,
        given: &[(Location, &Argument)],
    ) -> Domain {
        let subjects = match declared_at(program, subject) {
            None => named_subject(program, subject),
            Some(at) => match self.domains.get(&at) {
                Some(Domain::Types { roots, steps }) => {
                    return Domain::Types {
                        roots: Rc::clone(roots),
                        steps: steps + 1,
                    };
                }
                Some(Domain::Keys(_)) => return Domain::none(),
                None => given.iter().find_map(|(own, argument)| match argument {
                    Argument::Type(ty) if *own == at => Some(ty.clone()),
                    _ => None,
                }),
            },
        };
        Domain::Types {
            roots: subjects.into_iter().collect(),
            steps: 1,
        }
    }

    /// The non-empty key domain declared at `at`, if any. A type that a
    /// quantifier binds is no key.
    fn keys_of(&self, at: Location) -> Option<&[Argument]> {
        match self.domains.get(&at)? {
            Domain::Keys(values) if !values.is_empty() => Some(values.as_slice()),
            _ => None,
        }
    }

    /// True where at least one of `names` has a non-empty key domain.
    fn has_keys(&self, names: &[Location]) -> bool {
        names.iter().any(|at| self.keys_of(*at).is_some())
    }

    /// Origins inside a quantifier whose domain is already empty without
    /// searching struct fields.
    fn empty_bodies(&self) -> HashSet<OriginId> {
        let mut unvisited = HashSet::new();
        for (node, name) in &self.nodes {
            let empty = match &self.domains[name] {
                Domain::Keys(keys) => keys.is_empty(),
                Domain::Types { roots, .. } => roots.is_empty(),
            };
            if empty && let Some(body) = node.iteration_body() {
                unvisited.extend(body.operations().map(|inner| inner.used.at));
            }
        }
        unvisited
    }
}

/// The passes that quantifiers are known to make (GEN-10a).
#[derive(Default)]
struct Passes {
    /// What is written in the body of one that is known to make none, or not
    /// known to make one.
    unvisited: HashSet<OriginId>,
    /// What is written in the body of one that [`FieldSearch`] does not tell.
    past_limit: HashSet<OriginId>,
}

impl Passes {
    /// Those of the `quantifiers` among `around`. Each is judged by itself: a
    /// type that leads through the most fields is a pass of all that are over
    /// the fields of one name.
    fn of(program: &Program, quantifiers: &Quantifiers, around: &HashSet<OriginId>) -> Self {
        let mut passes = Self::default();
        let mut search = FieldSearch::of(program);
        for (node, name) in &quantifiers.nodes {
            if !around.contains(&node.used.at) || passes.unvisited.contains(&node.used.at) {
                continue;
            }
            let visits = match &quantifiers.domains[name] {
                Domain::Keys(keys) => Ok(!keys.is_empty()),
                Domain::Types { roots, steps } => search.any_leads(roots, *steps),
            };
            let bodies = match visits {
                Ok(true) => continue,
                Ok(false) => &mut passes.unvisited,
                Err(PastLimit) => &mut passes.past_limit,
            };
            if let Some(body) = node.iteration_body() {
                bodies.extend(body.operations().map(|inner| inner.used.at));
            }
        }
        passes
    }

    /// The first of the reads in `outcomes` that is in a pass and outside its
    /// tuple, or else the first whose check or pass search hit a GEN-13 limit
    /// and is not known to be unvisited.
    fn first_of(&self, outcomes: Vec<(&SourceUse, ReadCheck)>) -> Option<OutsideIndex> {
        let mut untold = None;
        for (read, outcome) in outcomes {
            let at = &read.used.at;
            if self.unvisited.contains(at) {
                continue;
            }
            match outcome {
                ReadCheck::Outside(found) if !self.past_limit.contains(at) => {
                    return Some(OutsideIndex::Visited(found));
                }
                ReadCheck::Outside(found) => {
                    untold.get_or_insert(OutsideIndex::PastLimit(found));
                }
                ReadCheck::PastLimit(index_at) => {
                    untold.get_or_insert(OutsideIndex::PastKeyLimit(index_at));
                }
            }
        }
        untold
    }
}

/// A [`FieldSearch`] met a bound of GEN-13.
struct PastLimit;

/// A search for a type that a number of steps, each from a struct to the type
/// of one of its fields, lead to. It ends at the first.
struct FieldSearch<'p> {
    program: &'p Program,
    /// Each struct application visited, with the fewest steps that it is known
    /// not to lead through: `usize::MAX` where none is known.
    short: HashMap<(String, Option<StructWidths>), usize>,
    /// GEN-13d: how many of them each generic struct has. Only distinct
    /// applications of one declaration count together.
    generic_visits: HashMap<(usize, usize), usize>,
}

impl<'p> FieldSearch<'p> {
    fn of(program: &'p Program) -> Self {
        Self {
            program,
            short: HashMap::new(),
            generic_visits: HashMap::new(),
        }
    }

    /// Whether `steps` steps from one of `types` lead to a type.
    fn any_leads(&mut self, types: &[Type], steps: usize) -> Result<bool, PastLimit> {
        for ty in types {
            if self.leads(ty, steps)? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn leads(&mut self, ty: &Type, steps: usize) -> Result<bool, PastLimit> {
        if steps == 0 {
            return Ok(true);
        }
        let Type::Named {
            module,
            declaration,
            kind: NamedKind::Struct,
            widths,
            arguments,
            ..
        } = ty
        else {
            return Ok(false);
        };
        let id = (*module, *declaration);
        let written = bounded_instance_key(&self.program.limits, id, arguments, &[], &[]);
        let key = (written.ok_or(PastLimit)?, widths.clone());
        match self.short.get(&key) {
            Some(short) if *short <= steps => return Ok(false),
            Some(_) => {}
            None => {
                if !arguments.is_empty() {
                    let visits = self.generic_visits.entry(id).or_default();
                    *visits += 1;
                    if *visits > self.program.most_instances() {
                        return Err(PastLimit);
                    }
                }
                self.short.insert(key.clone(), usize::MAX);
            }
        }
        let fields = field_types(self.program, ty).flatten().unwrap_or_default();
        if self.any_leads(&fields, steps - 1)? {
            return Ok(true);
        }
        let short = self.short.entry(key).or_insert(steps);
        *short = steps.min(*short);
        Ok(false)
    }
}

/// GEN-17a: the keys of `pack` that are known at the call. One that only an
/// instance settles is judged there (GEN-7).
fn known_keys(pack: &TypePackArgument) -> Vec<Argument> {
    let keys: &[PackKey] = if exact(pack) {
        &pack.keys
    } else {
        reflected_prefix(pack)
    };
    keys.iter()
        .filter_map(|key| {
            let value = match key {
                PackKey::Name(name) => ConstantValue::Str(name.clone()),
                PackKey::Position(position) => ConstantValue::Int(i64::try_from(*position).ok()?),
            };
            // The text is for reports of a constant, and none is made of this one.
            Some(Argument::Constant(Constant {
                text: String::new(),
                value,
            }))
        })
        .collect()
}

/// GEN-17c: whether `pack` has `key`. An entry that is the marker of a pack
/// of the caller's stands for as many types as that one takes, which `caller`
/// says: a position that only some of those lengths reach is not told
/// (GEN-10). `names` is whether the pack's entries may be under names that a
/// function or a named pack of the call gives.
fn has_key(
    pack: &TypePackArgument,
    key: &ConstantValue,
    names: bool,
    caller: &dyn Fn(Location) -> StatedPack,
) -> Option<bool> {
    if exact(pack) {
        return Some(pack.member(key).is_some());
    }
    let Some(key) = PackKey::from_constant(key) else {
        return Some(false);
    };
    let (mut fewest, mut most) = (0u64, Some(0u64));
    for ty in &pack.types {
        let (low, high) = match pack.element_source(ty).0 {
            Some(source) => {
                let source = caller(source);
                (source.fewest, source.most)
            }
            None => (1, Some(1)),
        };
        fewest = fewest.saturating_add(low);
        most = most.zip(high).map(|(most, high)| most.saturating_add(high));
    }
    // GEN-32 (proposed): the call gave each of the types its key.
    if pack.keys_from_arguments {
        return Some(pack.keys.contains(&key));
    }
    if let Some(has) = pack.pending_membership(&key) {
        return Some(has);
    }
    // GEN-17a: the callback's fixed inputs have known keys even
    // where the positions standing for a forwarded tail do not.
    let fixed = reflected_prefix(pack);
    let prefix = pack.known_keys();
    if fixed.contains(&key) || matches!(key, PackKey::Name(_)) && prefix.contains(&key) {
        return Some(true);
    }
    // GEN-17a: a named fixed input occupies its slot without giving
    // it a positional key. No suffix can supply that position.
    if matches!(key, PackKey::Position(position) if position < fixed.len()) {
        return Some(false);
    }
    // A pack with no entry has no key, by name or by position.
    if most == Some(0) {
        return Some(false);
    }
    if let PackKey::Position(position) = key
        && most.is_some_and(|most| position as u64 >= most)
    {
        return Some(false);
    }
    if !names {
        return match key {
            PackKey::Position(position) => ((position as u64) < fewest).then_some(true),
            PackKey::Name(_) => Some(false),
        };
    }
    // GEN-17a: names survive reflection. Positions in the caller's
    // suffix count from zero after the fixed inputs, including named ones.
    let source = caller(pack.key_source?);
    // FN-8b: a written positional argument may bind to a named input.
    // Its placeholder neither shifts suffix keys nor proves absence.
    let unbound =
        pack.reflected.is_none() && prefix.iter().any(|key| matches!(key, PackKey::Position(_)));
    let key = match key {
        PackKey::Position(_) if unbound => return None,
        PackKey::Position(position) => PackKey::Position(position - fixed.len()),
        name => name,
    };
    let stated = source.keys.iter().find(|(stated, _)| *stated == key);
    // Where the keys stated are as many as its entries, it has no other.
    let all = most.is_some_and(|most| {
        present(&source.keys).count() as u64 >= most.saturating_sub(prefix.len() as u64)
    });
    stated
        .map(|(_, has)| *has)
        .or(all.then_some(false))
        .filter(|has| *has || !unbound)
}

/// Each key that `keys` states a pack has, once.
fn present(keys: &[(PackKey, bool)]) -> impl Iterator<Item = &PackKey> {
    let earlier = |at: usize, key: &PackKey| keys[..at].iter().any(|(own, has)| *has && own == key);
    let stated = keys.iter().enumerate().filter(|(_, (_, has))| *has);
    stated.filter_map(move |(at, (key, _))| (!earlier(at, key)).then_some(key))
}

/// What is known of a pack of the body that a call gives on.
pub(in crate::values) struct GivenPack {
    /// The fewest types an instance gives it.
    pub(in crate::values) fewest: u64,
    /// The most, where there is a most.
    pub(in crate::values) most: Option<u64>,
    /// The keys it is stated to have.
    pub(in crate::values) keys: Vec<ConstantValue>,
}

impl Typer<'_> {
    /// GEN-10, GEN-17c. Distinct required keys each occupy one entry.
    pub(in crate::values) fn stated_widths(&self, source: Location) -> (u64, Option<u64>) {
        self.stated_pack(source).lengths()
    }

    /// GEN-17a/b: retain both positive and negative key evidence for
    /// member projections after a tuple equality settles the input types.
    pub(in crate::values) fn pending_pack_keys(
        &self,
        start: usize,
        source: Option<Location>,
    ) -> PendingPackKeys {
        let stated = source.map(|at| self.stated_pack(at)).unwrap_or_default();
        PendingPackKeys {
            start,
            present: present(&stated.keys).cloned().collect(),
            absent: stated
                .keys
                .into_iter()
                .filter_map(|(key, has)| (!has).then_some(key))
                .collect(),
        }
    }

    /// GEN-10a, GEN-17: whether `pack`, what a call gives the callee's pack at
    /// `at`, has `key` in every instance. A fixed entry keeps its key beside a
    /// pack that may be empty.
    pub(super) fn always_has_key(
        &self,
        (at, pack): (Location, &TypePackArgument),
        key: &ConstantValue,
    ) -> bool {
        let program = self.env.program;
        let names = callable_of(program, at).is_some_and(|(_, callee)| takes_names(callee, at));
        // GEN-17a, condition 3: a position is no name.
        let misread = matches!(key, ConstantValue::Int(_)) && only_names(program, at);
        !misread && has_key(pack, key, names, &|source| self.stated_pack(source)) == Some(true)
    }

    /// What the body states of `pack`, a type pack of its own.
    pub(in crate::values) fn given_pack(&self, pack: Location) -> GivenPack {
        let stated = self.stated_pack(pack);
        let keys = present(&stated.keys).filter_map(|key| match key {
            PackKey::Name(name) => Some(ConstantValue::Str(name.clone())),
            PackKey::Position(at) => i64::try_from(*at).ok().map(ConstantValue::Int),
        });
        GivenPack {
            fewest: stated.fewest,
            most: stated.most,
            keys: keys.collect(),
        }
    }

    /// GEN-8. Before candidate selection, all selector names intercept
    /// spread entries. Pick a stable diagnostic when several could match.
    pub(in crate::values) fn spread_selector<'s>(
        &self,
        source: Location,
        selectors: impl Iterator<Item = &'s str>,
    ) -> Option<&'s str> {
        let pack = self.stated_pack(source);
        let excludes = pack.excludes_name();
        selectors.filter(|name| !excludes(name)).min()
    }

    /// FN-19: a spread retains its keys where no entry can be
    /// consumed by another slot.
    pub(in crate::values) fn spread_keys_avoid_slots<'s>(
        &self,
        source: Location,
        slots: impl Iterator<Item = (&'s str, Option<Pack>, bool)>,
        mut aside: impl Iterator<Item = &'s str>,
        receiver: usize,
    ) -> bool {
        let source = self.stated_pack(source);
        let known_names = present(&source.keys)
            .filter(|key| matches!(key, PackKey::Name(_)))
            .count() as u64;
        let all_named = source.most.is_some_and(|most| known_names >= most);
        // GEN-17a: the position of an unnamed entry is below the width.
        // Count distinct exclusions instead of walking a potentially large bound.
        let no_positions = all_named
            || source.most.is_some_and(|most| {
                let excluded: std::collections::HashSet<_> = source
                    .keys
                    .iter()
                    .filter_map(|(key, has)| match key {
                        PackKey::Position(at) if !has && (*at as u64) < most => Some(*at),
                        _ => None,
                    })
                    .collect();
                excluded.len() as u64 == most
            });
        // GEN-8, EXPR-2. Even an occupied slot can intercept a name
        // (a duplicate). Only positions skip slots that are already filled.
        let avoids = source.excludes_name();
        aside.all(&avoids)
            && slots
                .enumerate()
                .all(|(index, (name, pack, skips_position))| match pack {
                    Some(Pack::Named) => index == receiver,
                    Some(Pack::Positional) => no_positions,
                    None => avoids(name) && (no_positions || skips_position),
                })
    }

    /// GEN-17c: only positive key evidence identifies the key at a
    /// position when the pack also accepts named entries.
    pub(super) fn states_pack_key(&self, pack: Location, value: &ConstantValue) -> bool {
        PackKey::from_constant(value)
            .is_some_and(|key| self.stated_pack(pack).keys.contains(&(key, true)))
    }

    /// GEN-17: whether an admission read already has evidence for a key.
    pub(in crate::values) fn admission_has_pack_key(&self, member: &Type, guards: usize) -> bool {
        let Type::PackMember {
            pack,
            key,
            by_position,
            ..
        } = member
        else {
            return false;
        };
        let pack = *pack;
        let signature = self.env.signature;
        signature
            .parameters
            .iter()
            .map(|parameter| &parameter.ty)
            .chain(&signature.result)
            .any(|ty| ty.any_part(&|part| same_type(part, member) == Some(true), &|_| false))
            // A minimum length proves positions in a tuple or a positional pack.
            || guaranteed_member(self.env.program, pack, key, *by_position)
                && (*by_position || !keyed_by_name(self.env.program, pack))
            || self.states_pack_key(pack, &key.value)
            || self.flow.admission_guards()[..guards]
                .iter()
                .any(|(guard, selected)| {
                    self.guard_establishes_key(guard, *selected, pack, &key.value)
                })
    }

    /// CTRL-16: a selected Boolean arm can establish the key its guard tests.
    fn guard_establishes_key(
        &self,
        guard: &SourceUse,
        selected: bool,
        pack: Location,
        key: &ConstantValue,
    ) -> bool {
        let guard = guard.ungrouped();
        if let Some((short, left, right)) = guard.value_connective() {
            let holds = |part| self.guard_establishes_key(part, selected, pack, key);
            return if selected == short {
                holds(&left) && holds(&right)
            } else {
                holds(&left) || holds(&right)
            };
        }
        match guard.term() {
            Term::Apply {
                head: Head::Identity(CoreName::Unary(UnaryOperator::Not)),
                ..
            } => guard
                .operand(Operand::Sole)
                .is_some_and(|inner| self.guard_establishes_key(&inner, !selected, pack, key)),
            Term::Apply {
                head:
                    Head::Identity(CoreName::Binary(
                        operator @ (BinaryOperator::Equal | BinaryOperator::NotEqual),
                    )),
                ..
            } => {
                let equal = selected == (*operator == BinaryOperator::Equal);
                [
                    (Operand::Left, Operand::Right),
                    (Operand::Right, Operand::Left),
                ]
                .into_iter()
                .any(|(constant, inner)| {
                    let Some(constant) = guard.operand(constant) else {
                        return false;
                    };
                    let Ok(ConstantValue::Bool(value)) =
                        self.source_constant(&constant.ungrouped(), Some(&BOOL))
                    else {
                        return false;
                    };
                    guard.operand(inner).is_some_and(|inner| {
                        self.guard_establishes_key(&inner, equal == value, pack, key)
                    })
                })
            }
            _ => {
                selected
                    && self
                        .tested_guard_key(&guard, pack)
                        .is_some_and(|tested| tested.same(key) == Some(true))
            }
        }
    }

    /// GEN-17c: a value membership guard stores the pack in the synthesized
    /// domain's input. That domain has no written argument list.
    fn tested_guard_key(&self, guard: &SourceUse, pack: Location) -> Option<ConstantValue> {
        if guard.predicate() != Some(Predicate::Membership) {
            return None;
        }
        let (key, domain) = guard.predicate_pair()?;
        let subject = domain.view().entries().next()?.ungrouped();
        let binding = self.env.program.binding_of(subject.owner, subject.used)?;
        if !matches!(binding, Binding::Local { at, .. } if *at == pack) {
            return None;
        }
        self.source_constant(&key.ungrouped(), None).ok()
    }

    /// What the declaration of the body says of `pack`, a type pack of its
    /// own: its bounds (GEN-10), those of a function type that reads it
    /// (GEN-17), and the keys that the `requires` states it has or has not
    /// (GEN-7c, GEN-17c).
    pub(super) fn stated_pack(&self, pack: Location) -> StatedPack {
        let program = self.env.program;
        let signature = self.env.signature;
        let declared = pack_lengths(program, pack).unwrap_or((0, None));
        let (fewest, most) = reflected_widths(signature, pack, declared);
        let mut stated = StatedPack {
            fewest,
            most,
            named: takes_names(signature, pack),
            keys: Vec::new(),
        };
        let Some(own) = self.env.declaration.stated_condition(program) else {
            return stated;
        };
        let mut conjuncts = Vec::new();
        conjoined_terms(
            &own,
            &|node| node.predicate() != Some(Predicate::And),
            &mut conjuncts,
        );
        for node in conjuncts {
            let Some((node, negated)) = peel_negation(node) else {
                continue;
            };
            let key = self
                .quantified_key(&node, pack)
                .or_else(|| self.stated_key(&node, pack).map(|key| (key, true)));
            stated
                .keys
                .extend(key.map(|(key, present)| (key, present != negated)));
        }
        // Each key is an entry of its own. A position counts the entries
        // before it, those under names too where a function has them.
        let mut entries = present(&stated.keys).count() as u64;
        for (key, has) in &stated.keys {
            if let PackKey::Position(at) = key {
                let at = *at as u64;
                if *has {
                    entries = entries.max(at.saturating_add(1));
                } else if !stated.named {
                    // An entry under a name has no position, so a pack that
                    // may have one can be longer than its positions.
                    stated.most = stated.most.into_iter().chain([at]).min();
                }
            }
        }
        stated.fewest = stated.fewest.max(entries);
        stated
    }

    /// GEN-10a, GEN-17c: a singleton key test supplies membership evidence.
    fn quantified_key(&self, node: &SourceUse, pack: Location) -> Option<(PackKey, bool)> {
        let view = self.view_of(node.iteration_domain()?, pack)?;
        if view.bare_name() != Some("arg_keys") {
            return None;
        }
        let (operand, present) = quantified_operand(node)?;
        let key = PackKey::from_constant(&self.source_constant(&operand, None).ok()?)?;
        Some((key, present))
    }

    /// The key that `node` says is in `arg_keys` of the pack at `pack`.
    fn stated_key(&self, node: &SourceUse, pack: Location) -> Option<PackKey> {
        PackKey::from_constant(&self.tested_key(node, pack)?)
    }

    /// The constant a membership test uses, including a symbolic key.
    fn tested_key(&self, node: &SourceUse, pack: Location) -> Option<ConstantValue> {
        if node.predicate() != Some(Predicate::Membership) {
            return None;
        }
        let (key, domain) = node.predicate_pair()?;
        if self.view_of(domain, pack)?.bare_name() != Some("arg_keys") {
            return None;
        }
        self.source_constant(&key.ungrouped(), None).ok()
    }

    /// The view that `domain` is of the pack at `pack`: `types(Us)` or
    /// `arg_keys(Us)`.
    fn view_of(&self, domain: SourceUse, pack: Location) -> Option<SourceUse> {
        let (view, name) = pack_view(domain)?;
        let binding = self.env.program.binding_of(name.owner, name.used)?;
        matches!(binding, Binding::Local { at, .. } if *at == pack).then_some(view)
    }
}

/// GEN-17c: whether `pack`, the callee's at `at`, has the key `value`, which a
/// quantifier binds where `bound`. A key of another of the caller's packs whose
/// keys are positions stands for one with the same number.
pub(super) fn asked_key(
    (program, scope): (&Program, &PackScope<'_>),
    (at, pack): (Location, &TypePackArgument),
    (value, bound): (&ConstantValue, Option<&ConstraintKey<'_>>),
) -> Option<bool> {
    let answer = told_key((program, scope), (at, pack), (value, bound));
    // FN-8b: what a pack declared `for f` takes are inputs of `f`, whichever
    // each one is, as is an entry that the call writes or gives no name. So no
    // instance has an entry in it and none in the pack that names those inputs.
    let within = || {
        let of = bound?.entry.as_ref()?.pack;
        keys_within(program, of, at).then_some(true)
    };
    if answer == Some(true) {
        return answer;
    }
    within().or(answer)
}

/// The same by the keys of `pack` and the bound key alone.
fn told_key(
    (program, scope): (&Program, &PackScope<'_>),
    (at, pack): (Location, &TypePackArgument),
    (value, bound): (&ConstantValue, Option<&ConstraintKey<'_>>),
) -> Option<bool> {
    let names = (scope.takes_names)(pack);
    if let Some(key) = bound.and_then(|key| key.named) {
        return key.within(program, (at, pack), names);
    }
    // GEN-17a, condition 3: a position is no name.
    if matches!(value, ConstantValue::Int(_)) && only_names(program, at) {
        return Some(false);
    }
    if bound.is_some_and(|key| !key.exact) {
        return Some(pack.member(value).is_some());
    }
    has_key(pack, value, names, scope.caller_pack)
}

/// GEN-10a, GEN-17c: `any k { k == x }` asks for membership and
/// `each k { k != x }` asks for absence, including over an empty pack.
pub(super) fn quantified_operand(node: &SourceUse) -> Option<(SourceUse, bool)> {
    let present = match node.quantifier()? {
        CollectionMode::Any => true,
        CollectionMode::All => false,
        _ => return None,
    };
    let bound = node.quantifier_name()?;
    let name = bound.text.as_ref();
    let (compared, negated) = peel_negation(node.iteration_body()?)?;
    let equal = present != negated;
    let predicate = if equal {
        Predicate::Equal
    } else {
        Predicate::NotEqual
    };
    if compared.predicate() != Some(predicate) {
        return None;
    }
    let (left, right) = compared.predicate_pair()?;
    let (left, right) = (left.ungrouped(), right.ungrouped());
    let left_is_key = left.bare_name() == Some(name);
    let right_is_key = right.bare_name() == Some(name);
    let operand = match (left_is_key, right_is_key) {
        (true, false) => right,
        (false, true) => left,
        _ => return None,
    };
    let is_key = |part: SourceUse| part.bare_name() == Some(name);
    if operand.operations().any(is_key) {
        return None;
    }
    Some((operand, present))
}

/// GEN-15: read through groups and count negations by their parity.
fn peel_negation(node: SourceUse) -> Option<(SourceUse, bool)> {
    let mut node = node.condition_term();
    let mut negated = false;
    while node.predicate() == Some(Predicate::Not) {
        node = node.operand(Operand::Sole)?.condition_term();
        negated = !negated;
    }
    Some((node, negated))
}

/// GEN-13, EXPR-7: the quantifier field search reads the program's limits on
/// instances of one struct, type nesting and argument length, and reports
/// `generic.instance_limit` at the initiating call with the configured count.
#[test]
fn field_search_honors_program_limits() {
    use crate::limits::{Limit, Limits};
    use hgl_diagnostics::Code;

    let source = "module m\n\
         struct Row { v: i64 }\n\
         struct Tag<const n: i64> { v: i64 }\n\
         struct Box<T> { v: T }\n\
         struct Deep { row: Row }\n\
         struct Wide {\n\
             a: Tag<0>\n\
             b: Tag<1>\n\
             c: Box<list<i64>>\n\
             d: Deep\n\
         }\n\
         const fn f<...Ts>(xs: ...Ts) -> i64\n\
             requires each p in arg_keys(Ts) {\n\
                 p == p || any T in field_types(Wide) {\n\
                     any F in field_types(T) {\n\
                         any G in field_types(F) { (7, 9)[p] == 7 }\n\
                     }\n\
                 }\n\
             } => 1\n\
         const fn e() -> i64 => f(1, 2, 3)\n";
    let call = source.find("f(1, 2, 3)").unwrap() as u32;
    let call_span = hgl_source::Span::new(call, call + "f(1, 2, 3)".len() as u32);
    let tuple_index = Code::Catalogued(crate::codes::TUPLE_INDEX);
    let instance_limit = Code::Catalogued(crate::codes::INSTANCE_LIMIT);

    // Within the limits, `FieldSearch` reaches `Deep -> Row -> i64`, so the
    // outside index is visited and reported as `tuple.index`.
    for limits in [Limits::DEFAULT, Limits::DEFAULT.with(Limit::Instances, 2)] {
        let diagnostics = crate::pipeline::check_values_with_limits(source, limits);
        let [report] = diagnostics.as_slice() else {
            panic!("expected one report, got {diagnostics:?}");
        };
        assert_eq!(report.code, tuple_index, "{report:?}");
        assert_eq!(report.primary.span, call_span, "{report:?}");
    }

    // Past any of the three limits `FieldSearch` checks, the search stops with
    // `PastLimit`, reporting `generic.instance_limit` at the initiating call
    // with the program's configured `Instances` value.
    for (limits, shown) in [
        (Limits::DEFAULT.with(Limit::Instances, 1), "1"),
        (
            Limits::DEFAULT
                .with(Limit::TypeNesting, 1)
                .with(Limit::Instances, 1_u64 << 32),
            "4294967296",
        ),
        (Limits::DEFAULT.with(Limit::ArgumentText, 24), "4096"),
    ] {
        let diagnostics = crate::pipeline::check_values_with_limits(source, limits);
        let [report] = diagnostics.as_slice() else {
            panic!("expected one report, got {diagnostics:?}");
        };
        assert_eq!(report.code, instance_limit, "{report:?}");
        assert_eq!(report.rule, Some("GEN-13"), "{report:?}");
        assert_eq!(report.primary.span, call_span, "{report:?}");
        assert!(
            report
                .message
                .contains(&format!("more than {shown} instances of one struct")),
            "{report:?}"
        );
    }
}

/// GEN-13, EXPR-7, GEN-10a: quantifier-key combinations for a tuple index
/// honor `Limit::Instances`, report `generic.instance_limit` at the initiating
/// call when exhausted, preserve `tuple.index` when a bad combination is
/// reached within the limit, and do not consume combinations for unused keys
/// inside a nested literal selection (#6088, #6077, #5998).
#[test]
fn tuple_index_key_search_honors_instance_limit() {
    use crate::limits::{Limit, Limits};
    use hgl_diagnostics::Code;

    let tuple_index = Code::Catalogued(crate::codes::TUPLE_INDEX);
    let instance_limit = Code::Catalogued(crate::codes::INSTANCE_LIMIT);

    // Four combinations `(0,0), (0,1), (1,0), (1,1)`: at limit 4 all finish
    // with index zero; at limit 3 the 4th combination hits `generic.instance_limit`.
    let zero_source = "module m\n\
         const fn f<...Ts>(xs: ...Ts) -> i64\n\
             requires any p0 in arg_keys(Ts) {\n\
                 any p1 in arg_keys(Ts) { p0 == p0 || (1, 2)[(p0 + p1) * 0] == 1 }\n\
             } => 1\n\
         const fn e() -> i64 => f(1, 1)\n";
    let call = zero_source.find("f(1, 1)").unwrap() as u32;
    let call_span = hgl_source::Span::new(call, call + "f(1, 1)".len() as u32);
    assert!(
        crate::pipeline::check_values_with_limits(
            zero_source,
            Limits::DEFAULT.with(Limit::Instances, 4),
        )
        .is_empty()
    );
    let diagnostics = crate::pipeline::check_values_with_limits(
        zero_source,
        Limits::DEFAULT.with(Limit::Instances, 3),
    );
    let [report] = diagnostics.as_slice() else {
        panic!("expected one report, got {diagnostics:?}");
    };
    assert_eq!(report.code, instance_limit, "{report:?}");
    assert_eq!(report.rule, Some("GEN-13"), "{report:?}");
    assert_eq!(report.primary.span, call_span, "{report:?}");
    assert!(
        report.message.contains("more than 3 combinations"),
        "{report:?}"
    );

    // Control with a bad combination `(1, 1)` on the 4th step: reported as
    // `tuple.index` when reachable within the limit, and `generic.instance_limit`
    // when the limit stops before it.
    let bad_source = "module m\n\
         const fn f<...Ts>(xs: ...Ts) -> i64\n\
             requires any p0 in arg_keys(Ts) {\n\
                 any p1 in arg_keys(Ts) { p0 == p0 || (1, 2)[p0 + p1] == 1 }\n\
             } => 1\n\
         const fn e() -> i64 => f(1, 1)\n";
    let diagnostics = crate::pipeline::check_values_with_limits(
        bad_source,
        Limits::DEFAULT.with(Limit::Instances, 4),
    );
    let [report] = diagnostics.as_slice() else {
        panic!("expected one report, got {diagnostics:?}");
    };
    assert_eq!(report.code, tuple_index, "{report:?}");
    assert_eq!(report.rule, Some("EXPR-7"), "{report:?}");

    let diagnostics = crate::pipeline::check_values_with_limits(
        bad_source,
        Limits::DEFAULT.with(Limit::Instances, 3),
    );
    let [report] = diagnostics.as_slice() else {
        panic!("expected one report, got {diagnostics:?}");
    };
    assert_eq!(report.code, instance_limit, "{report:?}");
    assert_eq!(report.rule, Some("GEN-13"), "{report:?}");

    // Nested literal selection `(7, 9)[(0, p0..p7)[0]]` uses zero quantifier
    // combinations, so even `Limit::Instances = 1` succeeds with 20 arguments.
    let nested = (0..8).rev().fold(
        "p0 == p0 || (7, 9)[(0, p0, p1, p2, p3, p4, p5, p6, p7)[0]] == 7".to_string(),
        |body, depth| format!("any p{depth} in arg_keys(Ts) {{ {body} }}"),
    );
    let nested_source = format!(
        "module m\n\
         const fn f<...Ts>(xs: ...Ts) -> i64 requires {nested} => 1\n\
         const fn e() -> i64 => f({})\n",
        vec!["1"; 20].join(", ")
    );
    let diagnostics = crate::pipeline::check_values_with_limits(
        &nested_source,
        Limits::DEFAULT.with(Limit::Instances, 1),
    );
    assert!(diagnostics.is_empty(), "{diagnostics:?}");

    // Non-aggregate fallback attaches the related note to the index step that
    // actually names the quantifier keys rather than an earlier constant index.
    let fallback_source = "module m\n\
         const PAIR: tuple<tuple<i64, i64>, i64> = ((1, 2), 3)\n\
         const fn f<...Ts>(xs: ...Ts) -> i64\n\
             requires any p0 in arg_keys(Ts) {\n\
                 any p1 in arg_keys(Ts) { p0 == p0 || (PAIR, PAIR)[0][0][(p0 + p1) * 0] == 1 }\n\
             } => 1\n\
         const fn e() -> i64 => f(1, 1)\n";
    let key_text = "(p0 + p1) * 0";
    let key_start = fallback_source.find(key_text).unwrap() as u32;
    let key_span = hgl_source::Span::new(key_start, key_start + key_text.len() as u32);
    let diagnostics = crate::pipeline::check_values_with_limits(
        fallback_source,
        Limits::DEFAULT.with(Limit::Instances, 3),
    );
    let [report] = diagnostics.as_slice() else {
        panic!("expected one report, got {diagnostics:?}");
    };
    assert_eq!(report.code, instance_limit, "{report:?}");
    assert_eq!(report.rule, Some("GEN-13"), "{report:?}");
    assert!(
        report
            .related
            .iter()
            .any(|note| note.location.span == key_span),
        "expected related note at `{key_text}` ({key_span:?}), got {report:?}"
    );
}
