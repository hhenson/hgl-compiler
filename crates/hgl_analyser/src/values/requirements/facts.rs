//! What a condition implies wherever it holds: the categories of a type,
//! the types of each pack member, and the relations it joins (GEN-3,
//! GEN-15, GEN-17). Part of [`super`].

use super::*;

/// The types a candidate's `requires` admits for every member of one of
/// its type packs: the set of `each arg in arg_keys(As) { As[arg] in
/// {...} }` (GEN-3, GEN-17). Each type may name the member's key, `arg`,
/// whose declaration is at `key`.
pub(in crate::values) struct EachMemberSet {
    /// The type pack the set constrains.
    pub(in crate::values) pack: Location,
    /// The declaration site of the pack whose keys the quantifier visits
    /// (GEN-10): the set holds of a member only under a key that pack has.
    pub(in crate::values) visited: Option<Location>,
    /// The quantified key, to be replaced by a member's own key.
    pub(in crate::values) key: Location,
    /// The types written in the set, as the candidate declares them.
    pub(in crate::values) types: Vec<Type>,
}

/// Each [`EachMemberSet`] a candidate's `requires` states, among the
/// terms that hold wherever the condition does.
pub(in crate::values) fn each_member_sets(
    program: &Program,
    module: usize,
    candidate: &Declaration,
) -> Vec<EachMemberSet> {
    let Some(condition) = candidate.written_condition(program) else {
        return Vec::new();
    };
    let declared_in = &program.modules[module];
    let file = declared_in.files[candidate.file].file;
    let written = |node: &SourceUse| {
        program
            .written_of(node.owner, node.used)
            .map(|entry| &entry.ty)
    };
    let mut terms = Vec::new();
    conjoined_terms(
        &condition,
        &|kind| kind.quantifier() == Some(CollectionMode::All),
        &mut terms,
    );
    let mut sets = Vec::new();
    for term in terms {
        // `each` itself is the first name, and the key the second.
        let Some(key) = term.quantifier_name() else {
            continue;
        };
        let key = Location::new(file, key.span);
        let (Some((view, visited)), Some(body)) = (
            term.iteration_domain().and_then(pack_view),
            term.iteration_body(),
        ) else {
            continue;
        };
        if view.bare_name() != Some("arg_keys") {
            continue;
        }
        let mut relations = Vec::new();
        conjoined_relations(&body, &mut relations);
        for relation in relations {
            if relation.predicate() != Some(Predicate::Membership) {
                continue;
            }
            let Some((member, set)) = relation.predicate_pair() else {
                continue;
            };
            if !set.constraint_set() {
                continue;
            }
            let Some(Type::PackMember {
                pack,
                key: member_key,
                ..
            }) = written(&member)
            else {
                continue;
            };
            if !matches!(member_key.value, ConstantValue::Parameter { at, .. } if at == key) {
                continue;
            }
            let Some(types) = set
                .parts()
                .map(|item| written(&item).cloned())
                .collect::<Option<Vec<_>>>()
            else {
                continue;
            };
            sets.push(EachMemberSet {
                pack: *pack,
                visited: match program.binding_of(visited.owner, visited.used) {
                    Some(Binding::Local { at, .. }) => Some(*at),
                    _ => None,
                },
                key,
                types,
            });
        }
    }
    sets
}

/// The relations of a condition that hold wherever the condition does
/// (GEN-15).
pub(super) fn conjoined_relations(node: &SourceUse, relations: &mut Vec<SourceUse>) {
    conjoined_terms(node, &|kind| kind.relation(), relations);
}

/// Positive conjuncts implied by the condition. This supplies evidence
/// for admission only. GEN-3 bindings still require a written conjunction.
pub(super) fn implied_terms(
    node: &SourceUse,
    positive: bool,
    take: &dyn Fn(&SourceUse) -> bool,
    terms: &mut Vec<SourceUse>,
) {
    let node = &node.condition_term();
    match node.predicate() {
        Some(Predicate::Not) => {
            if let Some(inner) = node.operand(Operand::Sole) {
                implied_terms(&inner, !positive, take, terms);
            }
        }
        Some(Predicate::And | Predicate::Or)
            if (node.predicate() == Some(Predicate::And)) == positive =>
        {
            for side in node.parts() {
                implied_terms(&side, positive, take, terms);
            }
        }
        _ if positive && take(node) => terms.push(node.clone()),
        _ => {}
    }
}

/// The set of each requirement `name in {...}` in `node`: the relation
/// itself, the sides of an `&&`, and those in parentheses. Each must
/// hold, so the name is in every one of them.
pub(in crate::values) fn result_sets(
    program: &Program,
    node: &SourceUse,
    parameter: Location,
    sets: &mut Vec<SourceUse>,
) {
    let node = &node.condition_term();
    match node.predicate() {
        Some(Predicate::Membership | Predicate::Is | Predicate::Equal | Predicate::NotEqual) => {
            let Some((ref left, ref right)) = node.predicate_pair() else {
                return;
            };
            let named = left.named_type()
                && matches!(
                    program.binding_of(left.owner, left.used),
                    Some(Binding::Local { at, .. }) if *at == parameter
                )
                && right.constraint_set()
                && node.predicate() == Some(Predicate::Membership);
            if named {
                sets.push(right.clone());
            }
        }
        Some(Predicate::And) => {
            for side in node.parts() {
                result_sets(program, &side, parameter, sets);
            }
        }
        _ => {}
    }
}

/// GEN-3: whether `ty` is in one of `categories`. Only a nominal
/// declaration has a category, and a struct's is told by whether it is
/// abstract. An unresolved parameter can use facts stated by its own
/// declaration's requirement.
pub(in crate::values) fn category_holds(
    program: &Program,
    ty: &Type,
    categories: Categories,
) -> Option<bool> {
    match ty {
        // GEN-3d: `strip_null(U)` is a U that has no `?`, and is in no
        // category that is known where U has one or is not known.
        Type::StripNull(inner) => {
            return category_holds(program, inner, categories).filter(|held| *held);
        }
        // TYPE-9: the `atomic<U>` of an enum is that enum, and of a struct
        // a type of its own.
        Type::Atomic(inner) if names_parameter(inner) => {
            return if categories.intersection(Categories::ENUM).is_empty() {
                Some(false)
            } else {
                category_holds(program, inner, Categories::ENUM)
            };
        }
        // TYPE-16: a `delta<U>` can be a type of any category.
        Type::Delta(inner)
            if matches!(
                **inner,
                Type::Parameter { .. } | Type::PackMember { .. } | Type::StripNull(_)
            ) =>
        {
            return None;
        }
        _ => {}
    }
    if let Some(known) = Categories::of(program, ty) {
        return Some(known.is_some_and(|category| category.within(categories)));
    }
    let (at, subject) = match ty {
        Type::Parameter { at, .. } => (*at, CategorySubject::Parameter(*at)),
        Type::PackMember {
            pack,
            key,
            by_position,
            ..
        } => (
            *pack,
            CategorySubject::Member {
                pack: *pack,
                key,
                guaranteed: guaranteed_member(program, *pack, key, *by_position),
            },
        ),
        _ => return None,
    };
    for (index, module) in program.modules.iter().enumerate() {
        for (position, declaration) in module.declarations.iter().enumerate() {
            let Some((parameters, condition)) = required_of_body(program, (index, position)) else {
                continue;
            };
            if parameters.iter().any(|generic| generic.at == at) {
                let file = declaration.at.file;
                let facts = category_facts(&condition, program, file, subject, true);
                return categories.told_by(&facts);
            }
        }
    }
    None
}

/// The symbolic type whose declaration may state a category (GEN-3, GEN-17).
#[derive(Clone, Copy)]
pub(super) enum CategorySubject<'a> {
    /// A generic parameter, or a name a quantifier binds, by its site.
    Parameter(Location),
    /// A member of a type pack (GEN-17).
    Member {
        /// The site that declares the pack.
        pack: Location,
        /// The member's key.
        key: &'a Constant,
        /// Whether the pack must have it ([`guaranteed_member`]).
        guaranteed: bool,
    },
}

/// GEN-7, GEN-10 and GEN-17a: only an existing member inherits universal facts.
/// A non-negative key must be below the pack's effective minimum; a negative
/// key counts from the end within that minimum when selected by position from
/// a tuple expansion (`by_position`) or from a pack declared by position.
/// While an operator is read, the entries that it is given are there
/// ([`Program::given_entries`]).
pub(super) fn guaranteed_member(
    program: &Program,
    pack: Location,
    key: &Constant,
    by_position: bool,
) -> bool {
    if program.gives_entry(pack, &key.value) {
        return true;
    }
    let ConstantValue::Int(position) = key.value else {
        return false;
    };
    let Some((minimum, _)) = pack_lengths(program, pack) else {
        return false;
    };
    if position >= 0 {
        u64::try_from(position).is_ok_and(|position| position < minimum)
    } else {
        (by_position || !super::super::pack_lengths::keyed_by_name(program, pack))
            && position.unsigned_abs() <= minimum
    }
}

/// Facts implied by a true clause: the subject is in one of a set of
/// categories (`true`), or in none of them (`false`). Conjunction collects
/// facts; a disjunction keeps what both alternatives say, so
/// `S in struct || S in abstract struct` states a struct of either kind
/// (GEN-3). Negation reverses these operations rather than turning a
/// non-struct into an enum.
pub(super) fn category_facts(
    node: &SourceUse,
    program: &Program,
    file: FileId,
    subject: CategorySubject<'_>,
    positive: bool,
) -> Vec<(Categories, bool)> {
    let node = &node.condition_term();
    match node.predicate() {
        Some(Predicate::Not) => node.operand(Operand::Sole).map_or_else(Vec::new, |inner| {
            category_facts(&inner, program, file, subject, !positive)
        }),
        Some(Predicate::And | Predicate::Or) => {
            let Some((left, right)) = node.predicate_pair() else {
                return Vec::new();
            };
            let mut left = category_facts(&left, program, file, subject, positive);
            let right = category_facts(&right, program, file, subject, positive);
            if (node.predicate() == Some(Predicate::And)) == positive {
                left.extend(right);
                return left;
            }
            // Either side holds: in one of A or in one of B is in one of
            // both sets; in none of A or in none of B is in none of what
            // they share.
            let mut either = Vec::new();
            for &(stated, inside) in &left {
                for &(other, also) in &right {
                    let fact = match (inside, also) {
                        (true, true) => (stated.union(other), true),
                        (false, false) if !stated.intersection(other).is_empty() => {
                            (stated.intersection(other), false)
                        }
                        _ => continue,
                    };
                    if !either.contains(&fact) {
                        either.push(fact);
                    }
                }
            }
            either
        }
        None if positive && node.quantifier() == Some(CollectionMode::All) => {
            let at = match subject {
                CategorySubject::Parameter(at)
                | CategorySubject::Member {
                    pack: at,
                    guaranteed: true,
                    ..
                } => at,
                CategorySubject::Member {
                    guaranteed: false, ..
                } => return Vec::new(),
            };
            let (Some(view), Some(body)) = (node.iteration_domain(), node.iteration_body()) else {
                return Vec::new();
            };
            let names_subject = |name: &SourceUse| {
                matches!(
                    program.binding_of(name.owner, name.used),
                    Some(Binding::Local { at: declared, .. }) if *declared == at
                )
            };
            // GEN-10: over a type that is no struct an `each` over
            // `field_types(S)` does not hold, so where it must hold `S`
            // is a struct, abstract or not.
            if let Some((_, name)) = field_view(view.clone()) {
                return if names_subject(&name) {
                    vec![(Categories::ANY_STRUCT, true)]
                } else {
                    Vec::new()
                };
            }
            let Some((view, name)) = pack_view(view) else {
                return Vec::new();
            };
            if view.bare_name() != Some("types") || !names_subject(&name) {
                return Vec::new();
            }
            let Some(bound) = node.quantifier_name() else {
                return Vec::new();
            };
            category_facts(
                &body,
                program,
                file,
                CategorySubject::Parameter(Location::new(file, bound.span)),
                true,
            )
        }
        Some(relation @ (Predicate::Membership | Predicate::Is)) => {
            let Some((left, right)) = node.predicate_pair() else {
                return Vec::new();
            };
            // GEN-3e: what is an S is a struct of either kind where S is
            // abstract, and otherwise S itself. What is none is anything.
            let stated = if relation == Predicate::Is {
                let right = right.ungrouped();
                let parent = program.written_of(right.owner, right.used);
                match parent.and_then(|parent| Categories::of(program, &parent.ty)) {
                    Some(Some(Categories::ABSTRACT_STRUCT)) if positive => Categories::ANY_STRUCT,
                    Some(Some(category)) if positive => category,
                    _ => return Vec::new(),
                }
            } else if right.category_operand() {
                Categories::written(&right)
            } else {
                return Vec::new();
            };
            let matches = match subject {
                CategorySubject::Parameter(at) => matches!(
                    program.binding_of(left.owner, left.used),
                    Some(Binding::Local { at: declared, .. }) if *declared == at
                ),
                // GEN-17: a category asserted for one reflected key is
                // evidence only for that member.
                CategorySubject::Member { pack, key, .. } => program
                    .written_of(left.owner, left.used)
                    .is_some_and(|written| {
                        matches!(
                            &written.ty,
                            Type::PackMember { pack: written_pack, key: member_key, .. }
                                if *written_pack == pack
                                    && member_key.value.same(&key.value) == Some(true)
                        )
                    }),
            };
            if !matches {
                return Vec::new();
            }
            vec![(stated, positive)]
        }
        _ => Vec::new(),
    }
}
