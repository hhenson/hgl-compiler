//! The literals that a candidate's dependent packs capture, each read as a
//! type that the sets of its `requires` admit (EXPR-9, GEN-3, GEN-10, GEN-15,
//! GEN-17). Part of [`super`], which asks it while it takes a candidate.
//! [`super::literals`] says whether a reading by type alone counts (GEN-5i).

use super::*;

impl<'a> Typer<'a> {
    /// EXPR-9, GEN-17: a literal captured by a type pack is read as the
    /// one type the candidate's `requires` admits for its member that it
    /// is a value of. Until then the pack holds the literal's own reading,
    /// a list. So `map(add_bonus, items, ["bonus": 5])`, for a parameter
    /// `catalog: dict<str, i64>`, gives the literal whole as that
    /// dictionary (MAP-2), where `As[arg] in {Ps[arg], dict<K, Ps[arg]>}`.
    /// A type admitted is one in every conjoined set that holds of the
    /// member's key (GEN-10, GEN-15).
    ///
    /// The literals are read together, by a search over their readings:
    /// a set may name another member, `dict<str, As[anchor]>`, whose
    /// literal must be read first, so a literal is read once nothing its
    /// sets name is still unread, whatever the order of the arguments.
    /// A partial reading with which the `requires` already fails is not
    /// followed (GEN-3). The search stops at the second complete reading
    /// that holds: nothing here ranks one candidate's readings (GEN-3 only
    /// proposes how), so a literal they differ at and its two types are
    /// returned, and the call is ambiguous. A literal whose sets stay
    /// unknown keeps its own reading. Each reading judged spends the
    /// construct's allowance; where that is spent it is reported (local
    /// `reading.limit`) and the literals keep their own readings.
    ///
    /// Where the `requires` rules out every reading, the candidate can
    /// still settle what an integer literal is, if it reads each sequence
    /// as the candidates of `group` do (GEN-5i, condition 1). The literals
    /// then take such a reading, found by their types alone. Where neither
    /// that nor its contrary is shown, they keep their own readings.
    pub(super) fn fit_pack_literals(
        &mut self,
        (module, declaration, candidate, signature): (usize, usize, &Declaration, &Signature),
        generics: &[Argument],
        type_packs: &mut [hir::TypePackArgument],
        (given, bound): (&[Given], &[Place]),
        (widening, group): (bool, CandidateGroup<'_, 'a>),
    ) -> PackLiteralFit {
        let literal = |argument: &Given| {
            argument.explicit.is_none()
                && (argument.by_place || argument.node.as_ref().is_some_and(is_integer_written))
        };
        if !given.iter().any(literal) {
            return PackLiteralFit::default();
        }
        let sets =
            super::super::requirements::each_member_sets(self.env.program, module, candidate);
        if sets.is_empty() {
            return PackLiteralFit::default();
        }
        let mut literals = Vec::new();
        for (position, (argument, &place)) in given.iter().zip(bound).enumerate() {
            let Place::Pack(index, entry) = place else {
                continue;
            };
            if !literal(argument) {
                continue;
            }
            let Some(generic) = type_pack(&signature.parameters[index], &signature.generics) else {
                continue;
            };
            let reflected = self.env.program.modules[module]
                .dependent_packs
                .get(&signature.parameters[index].at)
                .and_then(|dependent| {
                    let callback = signature
                        .parameters
                        .iter()
                        .find(|parameter| parameter.at == dependent.function)?;
                    let Type::Function(template) = &callback.ty else {
                        return None;
                    };
                    let reflected = template.named_pack.as_ref()?;
                    signature
                        .generics
                        .iter()
                        .position(|generic| generic.at == reflected.at)
                });
            if let Some(slot) = type_packs
                .iter()
                .position(|pack| pack.parameter == generic)
                .filter(|&pack| entry < type_packs[pack].types.len())
            {
                literals.push(PackLiteral {
                    slot,
                    entry,
                    generic,
                    reflected,
                    position,
                });
            }
        }
        if literals.is_empty() {
            return PackLiteralFit::default();
        }
        let own: Vec<_> = signature
            .generics
            .iter()
            .map(|generic| generic.at)
            .collect();
        let map: Vec<_> = own.iter().copied().zip(generics).collect();
        let own_readings: Vec<_> = literals
            .iter()
            .map(|literal| type_packs[literal.slot].types[literal.entry].clone())
            .collect();
        let laws = candidate
            .requirement(self.env.program)
            .map_or_else(Vec::new, |condition| {
                self.candidate_laws((module, declaration), signature, &condition, given, bound)
            });
        let search = PackLiteralSearch {
            laws,
            module,
            declaration,
            signature,
            generics,
            sets: &sets,
            map: &map,
            own: &own,
            literals: &literals,
            given,
            own_readings: &own_readings,
            widening,
            by_type: None,
        };
        // An unread literal has no type: a set that names it is unknown.
        for literal in &literals {
            type_packs[literal.slot].types[literal.entry] = Type::Unknown;
        }
        let mut found = self.read_pack_literals(&search, type_packs, HashMap::new());
        // GEN-5i: a guard can prune a branch before a later literal
        // fails its type domain, even when every reading is a list.
        let by_type = !found.spent && found.readings.is_empty() && found.condition_failed;
        if by_type {
            let search = PackLiteralSearch {
                by_type: Some(group),
                ..search
            };
            found = self.read_pack_literals(&search, type_packs, found.fits);
        }
        let misfit = !found.spent && found.readings.is_empty() && !found.unproven;
        let chosen = match found.readings.first() {
            Some(first) if !found.spent => first,
            _ => &own_readings,
        };
        for (literal, ty) in literals.iter().zip(chosen) {
            type_packs[literal.slot].types[literal.entry] = ty.clone();
        }
        let ambiguous = match found.readings.as_slice() {
            [first, second] => (0..literals.len())
                .find(|&index| first[index] != second[index])
                .map(|index| {
                    let given = &given[literals[index].position];
                    AmbiguousLiteral {
                        at: given.value.at,
                        // EXPR-1: typing strips the groups, so the typed
                        // literal is the ungrouped occurrence.
                        source: given
                            .node
                            .as_ref()
                            .map(|node| node.view().ungrouped().site()),
                        types: vec![first[index].clone(), second[index].clone()],
                    }
                }),
            _ => None,
        };
        let mut unread_by_type = Vec::new();
        if by_type && !found.spent && !found.readings.is_empty() {
            let own = literals.iter().zip(own_readings);
            unread_by_type.extend(own.map(|(literal, ty)| (literal.slot, literal.entry, ty)));
        }
        PackLiteralFit {
            ambiguous,
            misfit,
            unread_by_type,
        }
    }

    /// Search the literals' readings from the start, all of them unread.
    /// `fits` is what an earlier search of the same literals tried.
    fn read_pack_literals(
        &mut self,
        search: &PackLiteralSearch<'_>,
        type_packs: &mut [hir::TypePackArgument],
        fits: HashMap<(usize, String), bool>,
    ) -> Found {
        let mut found = Found {
            fits,
            ..Found::default()
        };
        let mut unread: Vec<usize> = (0..search.literals.len()).collect();
        let mut reading = search.own_readings.to_vec();
        self.search_pack_literals(
            search,
            type_packs,
            (&mut unread, &mut reading),
            false,
            &mut found,
        );
        found
    }

    /// One step of [`Typer::fit_pack_literals`]. A literal no set
    /// constrains keeps its own reading. Independent single choices are
    /// taken together before branching on a known set. Where every unread
    /// literal waits on another, each is tried in turn with the types it
    /// already has: a cycle of members that only name one another has no
    /// finite reading, so some member of it takes a known type. `branched`
    /// is whether a choice has been made: only then is the `requires`
    /// judged here.
    fn search_pack_literals(
        &mut self,
        search: &PackLiteralSearch<'_>,
        type_packs: &mut [hir::TypePackArgument],
        (unread, reading): (&mut Vec<usize>, &mut Vec<Type>),
        branched: bool,
        found: &mut Found,
    ) {
        if search.ended(found) {
            return;
        }
        // Members read in another order can reach a partial reading the
        // search has already followed: it is not followed again.
        let mut partial: Vec<_> = reading.iter().map(Some).collect();
        for &index in unread.iter() {
            partial[index] = None;
        }
        if !found.visited.insert(format!("{partial:?}")) {
            return;
        }
        if unread.is_empty() {
            let holds = match search.by_type {
                Some(group) => self.counts_by_type(search, group, type_packs, reading, found),
                None => !branched || self.reading_holds(search, type_packs, found),
            };
            if holds && !found.readings.contains(reading) {
                found.readings.push(reading.clone());
            }
            return;
        }
        // GEN-17: all sets at this level see the same unread members.
        let markers: Vec<_> = unread
            .iter()
            .map(|&other| search.given[search.literals[other].position].value.at)
            .collect();
        for (&other, &at) in unread.iter().zip(&markers) {
            #[cfg(test)]
            super::tests::PACK_MARKERS.with(|count| count.set(count.get() + 1));
            let literal = &search.literals[other];
            type_packs[literal.slot].types[literal.entry] = Type::Parameter {
                name: String::new(),
                at,
            };
        }
        let mut settled = Vec::new();
        let mut remaining = Vec::new();
        let mut known = None;
        let mut waiting = Vec::new();
        for &index in unread.iter() {
            match self.pack_literal_types(search, type_packs, (index, &markers), found) {
                LiteralTypes::Free => settled.push((index, search.own_readings[index].clone())),
                LiteralTypes::Known(types) if types.is_empty() => {
                    known = Some((index, types));
                    break;
                }
                LiteralTypes::Known(mut types) if types.len() == 1 => {
                    settled.push((index, types.remove(0)));
                }
                LiteralTypes::Known(types) => {
                    remaining.push(index);
                    known.get_or_insert((index, types));
                }
                LiteralTypes::Waiting(types) => {
                    remaining.push(index);
                    waiting.push((index, types));
                }
            }
        }
        for &index in unread.iter() {
            let literal = &search.literals[index];
            type_packs[literal.slot].types[literal.entry] = Type::Unknown;
        }
        if known.as_ref().is_some_and(|(_, types)| types.is_empty()) {
            return;
        }
        if !settled.is_empty() {
            for (index, ty) in settled {
                let literal = &search.literals[index];
                type_packs[literal.slot].types[literal.entry] = ty.clone();
                reading[index] = ty;
            }
            self.search_pack_literals(
                search,
                type_packs,
                (&mut remaining, reading),
                branched,
                found,
            );
            for &index in unread.iter() {
                let literal = &search.literals[index];
                type_packs[literal.slot].types[literal.entry] = Type::Unknown;
            }
            return;
        }
        let choices = known.map_or(waiting, |choice| vec![choice]);
        for (index, types) in choices {
            let literal = &search.literals[index];
            let at = unread.iter().position(|&other| other == index);
            if let Some(at) = at {
                unread.remove(at);
            }
            for ty in types {
                type_packs[literal.slot].types[literal.entry] = ty.clone();
                reading[index] = ty;
                if !self.reading_holds(search, type_packs, found) {
                    continue;
                }
                self.search_pack_literals(search, type_packs, (unread, reading), true, found);
                if search.ended(found) {
                    break;
                }
            }
            type_packs[literal.slot].types[literal.entry] = Type::Unknown;
            if let Some(at) = at {
                unread.insert(at, index);
            }
            if search.ended(found) {
                break;
            }
        }
    }

    /// Whether the candidate's `requires` may hold with the literals read
    /// so far, those unread being unknown (GEN-3). Each judgement spends
    /// the construct's allowance.
    fn reading_holds(
        &mut self,
        search: &PackLiteralSearch<'_>,
        type_packs: &[hir::TypePackArgument],
        found: &mut Found,
    ) -> bool {
        if !self.may_reread() {
            found.spent = true;
            return false;
        }
        if search.by_type.is_some() {
            return self.search_told(search, type_packs) != literals::TypeCondition::Fails;
        }
        let holds = self
            .requires_told_with_options(
                (search.module, search.declaration),
                (search.generics, type_packs),
                (&search.laws, &[]),
                &[],
                None,
                None,
            )
            .and_then(|(_, held, _)| held)
            != Some(false);
        if !holds {
            found.condition_failed = true;
        }
        holds
    }

    /// The types the sets admit for one literal's member that it is a
    /// value of (GEN-10, GEN-15, GEN-17). Each unread literal's entry is
    /// marked while the sets are read, so that a type naming one is told
    /// from a type not yet known. Whether the literal is a value of a type
    /// does not depend on its siblings: each is asked once per literal.
    fn pack_literal_types(
        &mut self,
        search: &PackLiteralSearch<'_>,
        type_packs: &[hir::TypePackArgument],
        (index, markers): (usize, &[Location]),
        found: &mut Found,
    ) -> LiteralTypes {
        let own = search.given[search.literals[index].position].value.at;
        let stated = stated_member_types(search, type_packs, index, own, markers);
        let Some(stated) = stated else {
            return LiteralTypes::Free;
        };
        if stated.is_empty() {
            return LiteralTypes::Free;
        }
        // GEN-15: each conjoined set holds, so the member is in all. A type
        // any set knows is a choice where every other set holds it or still
        // waits on another member, which may yet hold it.
        let argument = &search.given[search.literals[index].position];
        let mut tried: Vec<&Type> = Vec::new();
        let mut fitting: Vec<Type> = Vec::new();
        for choice in stated.iter().flat_map(|(set, _)| set) {
            if tried.contains(&choice)
                || !argument
                    .node
                    .as_ref()
                    .is_some_and(|node| form_admits(node, choice))
                || !stated
                    .iter()
                    .all(|(set, waits)| *waits || set.contains(choice))
            {
                continue;
            }
            tried.push(choice);
            let fits = match found.fits.get(&(index, format!("{choice:?}"))) {
                Some(&fits) => fits,
                None => {
                    let fits = self.fits_argument_place(argument, choice, search.widening);
                    found.fits.insert((index, format!("{choice:?}")), fits);
                    fits
                }
            };
            if fits {
                fitting.push(choice.clone());
            }
        }
        let literal = &search.literals[index];
        let key = &type_packs[literal.slot].keys[literal.entry];
        let direct = literal
            .reflected
            .and_then(|generic| type_packs.iter().find(|pack| pack.parameter == generic))
            .and_then(|pack| {
                // GEN-17a: a placeholder position cannot name a literal's input.
                let entry = pack
                    .known_keys()
                    .iter()
                    .position(|candidate| candidate == key)?;
                Some(&pack.types[entry])
            })
            .filter(|ty| fitting.contains(ty));
        if let Some(node) = &argument.node
            && node.empty_collection()
        {
            // MAP-2, EXPR-9: an empty collection takes its parameter's type
            // in the callback its pack is for, not a same-named parameter of
            // another callback. With no direct reading, an empty sequence
            // loses only its dictionary readings, not list or set readings.
            if let Some(parameter) = direct {
                fitting.retain(|ty| *ty == *parameter);
            } else if node.ungrouped().sequence() {
                fitting.retain(|ty| !matches!(not_null(Some(ty)), Some(Type::Dict { .. })));
            }
        }
        if let Some(group) = search.by_type {
            fitting.retain(|ty| group.may_read_alike(self.env.program, argument, ty));
        }
        if stated.iter().any(|(_, waits)| *waits) {
            LiteralTypes::Waiting(fitting)
        } else {
            LiteralTypes::Known(fitting)
        }
    }
}

/// How one candidate's pack literals settled at the current literal precision.
#[derive(Default)]
pub(super) struct PackLiteralFit {
    /// A literal and two admitted types, where the readings are ambiguous.
    pub(super) ambiguous: Option<AmbiguousLiteral>,
    /// A literal fits no admitted type at this precision.
    pub(super) misfit: bool,
    /// Where the literals are read by type (GEN-5i): the pack, the entry and
    /// the type each has where the whole call does not show that this counts.
    pub(super) unread_by_type: Vec<(usize, usize, Type)>,
}

/// EXPR-9, GEN-3: a literal a candidate admits as two types. The
/// written operand is kept for the report's suggestion.
pub(in crate::values) struct AmbiguousLiteral {
    /// The typed literal, where the report is placed.
    pub(in crate::values) at: Location,
    /// The literal as written, when the argument was read from source.
    pub(in crate::values) source: Option<Site>,
    /// The two admitted types, in reading order.
    pub(in crate::values) types: Vec<Type>,
}

/// A literal a dependent pack captures, read by its candidate's sets
/// ([`Typer::fit_pack_literals`]).
pub(super) struct PackLiteral {
    /// Its pack's position in the candidate's type packs.
    slot: usize,
    /// Its entry in that pack.
    entry: usize,
    /// The generic parameter of its pack.
    generic: usize,
    /// The generic parameter of its designated callback's reflected pack.
    reflected: Option<usize>,
    /// Its position among the call's arguments.
    pub(super) position: usize,
}

/// What the search over a candidate's pack literals reads.
pub(super) struct PackLiteralSearch<'s> {
    /// GEN-18b answers shared by guard pruning and the GEN-5i retry.
    pub(super) laws: Vec<(crate::body::Site, Option<bool>)>,
    /// The module that declares the candidate, by its position in the program.
    pub(super) module: usize,
    /// The candidate's position among its module's declarations.
    pub(super) declaration: usize,
    /// The candidate's signature as declared.
    pub(super) signature: &'s Signature,
    /// What the trial gives each generic parameter, in declared order.
    pub(super) generics: &'s [Argument],
    sets: &'s [super::super::requirements::EachMemberSet],
    map: &'s [(Location, &'s Argument)],
    own: &'s [Location],
    /// The literals the dependent packs capture, in the order of the arguments.
    pub(super) literals: &'s [PackLiteral],
    /// The call's arguments, in the order written.
    pub(super) given: &'s [Given],
    /// Each literal's own reading, a list, in the order of `literals`.
    own_readings: &'s [Type],
    /// Whether this pass admits integer literals where an f64 is expected.
    widening: bool,
    /// Set where the literals are read by their types alone, the `requires`
    /// having ruled out every reading: the group whose reading of each
    /// sequence they take (GEN-5i).
    by_type: Option<CandidateGroup<'s, 's>>,
}

impl PackLiteralSearch<'_> {
    /// Whether nothing further is read: the allowance is spent, or there
    /// are readings enough, two to show an ambiguity and one by type.
    fn ended(&self, found: &Found) -> bool {
        let enough = if self.by_type.is_some() { 1 } else { 2 };
        found.spent || found.readings.len() >= enough
    }
}

/// The known types each set that holds of a literal's key states for
/// its member, in the order of the sets, each with whether it also has a
/// type naming another unread literal, marked at one of `unread`. A type
/// naming the member's own entry, marked at `own`, inside another,
/// `dict<str, As[a]>` for `As[a]`, is no type it can be, and is left out.
/// A set holding the member itself, `As[k] in {As[k], ...}`, admits every
/// type and constrains nothing. `None` where a set cannot be read: a type
/// in it stays unknown, or the pack its quantifier visits is not bound.
fn stated_member_types(
    search: &PackLiteralSearch<'_>,
    type_packs: &[hir::TypePackArgument],
    index: usize,
    own: Location,
    unread: &[Location],
) -> Option<Vec<(Vec<Type>, bool)>> {
    let literal = &search.literals[index];
    let pack_at = search.signature.generics[literal.generic].at;
    let key = type_packs[literal.slot]
        .keys
        .get(literal.entry)
        .and_then(super::super::pack_entries::pack_key_argument)?;
    let Argument::Constant(Constant {
        value: key_value, ..
    }) = &key
    else {
        return None;
    };
    let types = PackTypes::new(&search.signature.generics, type_packs);
    let mut stated = Vec::new();
    'sets: for set in search.sets.iter().filter(|set| set.pack == pack_at) {
        // GEN-10: the set holds of the keys its quantifier visits, those
        // of the pack it names, which may be another pack.
        let visited = set.visited.and_then(|at| {
            search
                .signature
                .generics
                .iter()
                .position(|generic| generic.at == at)
        });
        if visited != Some(literal.generic) {
            let pack = visited
                .and_then(|visited| type_packs.iter().find(|pack| pack.parameter == visited))?;
            if pack.member(key_value).is_none() {
                continue;
            }
        }
        let mut known = Vec::new();
        let mut waits = false;
        for ty in &set.types {
            let ty = substitute_within(ty, &[(set.key, &key)]);
            let ty = placed(types.project(&ty, search.map).ok()?, search.own);
            match ty {
                Type::Parameter { at, .. } if at == own => continue 'sets,
                _ if crate::declared::mentions(&ty, &[own]) => {}
                // A type the literal's form cannot be is not waited for.
                _ if crate::declared::mentions(&ty, unread) => {
                    waits |= search.given[literal.position]
                        .node
                        .as_ref()
                        .is_some_and(|node| form_admits(node, &ty));
                }
                _ if whole(&ty) => known.push(ty),
                _ => return None,
            }
        }
        stated.push((known, waits));
    }
    Some(stated)
}

/// Whether a literal written as `node` may be a value of a type of the
/// form of `ty`, by its brackets alone (EXPR-8, EXPR-9): brackets are a
/// sequence, which is a dictionary only of pairs; `{a,}` is a set; a
/// keyed brace is a dictionary or a struct; parentheses are a tuple.
/// Only what the form rules out is false.
pub(in crate::values) fn form_admits(node: &SourceUse, ty: &Type) -> bool {
    let node = node.ungrouped();
    let ty = not_null(Some(ty)).unwrap_or(ty);
    let collection = matches!(
        ty,
        Type::List { .. } | Type::Set(_) | Type::Dict { .. } | Type::Tuple(_)
    );
    // EXPR-9, TYPE-5: neither brackets nor braces construct a scalar.
    // TYPE-8 still permits boxing the literal as `any`.
    let scalar = matches!(ty, Type::Scalar(kind) if *kind != Scalar::Any);
    // CTRL-10, EXPR-9: a block or conditional passes its place to its
    // results. A scalar overload cannot take a braced tail either.
    if matches!(
        node.view().term(),
        Term::Region { .. } | Term::Select { .. }
    ) {
        return node
            .view()
            .contextual_values()
            .all(|part| form_admits(&part.retain(), ty));
    }
    match node.view().aggregate() {
        Some(Aggregate::Sequence | Aggregate::Braces) if scalar => false,
        Some(Aggregate::Sequence) => match ty {
            Type::Dict { .. } | Type::Set(_) => {
                // EXPR-9: the parser keeps entries uniform. Empty
                // brackets take either kind from their place.
                node.view()
                    .entries()
                    .next()
                    .is_none_or(|entry| entry.pair() == matches!(ty, Type::Dict { .. }))
            }
            Type::Tuple(_) => false,
            _ => true,
        },
        Some(Aggregate::Braces) if !node.view().keyed() => {
            matches!(ty, Type::Set(_)) || !collection
        }
        Some(Aggregate::Braces) => matches!(ty, Type::Dict { .. }) || !collection,
        Some(Aggregate::Product) => matches!(ty, Type::Tuple(_)) || !collection,
        _ => true,
    }
}

/// What the sets say of one unread literal ([`Typer::fit_pack_literals`]).
enum LiteralTypes {
    /// No set constrains it, or one cannot be read: it keeps its own reading.
    Free,
    /// Every type its sets admit is known: those it is a value of.
    Known(Vec<Type>),
    /// Some type waits on another literal: the known ones it is a value of.
    Waiting(Vec<Type>),
}

/// The complete readings that hold, at most two, whether the construct's
/// allowance was spent before the search ended, and the partial readings
/// already followed.
#[derive(Default)]
pub(super) struct Found {
    readings: Vec<Vec<Type>>,
    /// Whether the construct's allowance was spent before the search ended.
    pub(super) spent: bool,
    /// A possible reading was ruled out by another requirement, not by its type.
    condition_failed: bool,
    /// By type, a reading was neither shown to count at R3 nor shown not to.
    pub(super) unproven: bool,
    /// Each partial reading followed, written out: which literals are
    /// read, and as what.
    visited: HashSet<String>,
    /// Whether each literal, by its index, is a value of each type tried,
    /// written out.
    fits: HashMap<(usize, String), bool>,
}
