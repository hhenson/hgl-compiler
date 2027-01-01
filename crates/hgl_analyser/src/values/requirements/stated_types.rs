//! The types that the enclosing declaration's requirements state for its
//! parameters and pack members: the finite choices a call is tried with
//! (GEN-3, GEN-7, GEN-17). Part of [`super`].

use super::*;

impl Typer<'_> {
    /// GEN-7c: read direct type bounds on forwarded values. Try them
    /// alongside each ordinary type and reflected member trial.
    pub(super) fn stated_type_trials(
        &self,
        generics: &[Argument],
    ) -> Option<Vec<Vec<(usize, Type)>>> {
        let own = self.env.generic_locations();
        let forwarded: Vec<_> = generics
            .iter()
            .enumerate()
            .filter_map(|(slot, argument)| {
                let at = forwarded_parameter(argument)?;
                own.contains(&at).then_some((slot, at))
            })
            .collect();
        let computed: Vec<_> = generics
            .iter()
            .enumerate()
            .filter_map(|(slot, argument)| {
                let Argument::Constant(constant) = argument else {
                    return None;
                };
                if forwarded_parameter(argument).is_some() || !constant.value.names_one_of(&own) {
                    return None;
                }
                Some((
                    slot,
                    self.inferred_value_type(&constant.value, &|at| self.value_parameter(at))?,
                ))
            })
            .collect();
        if forwarded.is_empty() {
            return (!computed.is_empty()).then_some(vec![computed]);
        }
        // GEN-7c item 2: a declared type can supply a single-type domain.
        // A concrete list is evidence only for a directly forwarded
        // value in an unmarked struct slot (see plain_forwarding).
        let mut bounds: Vec<(Location, Vec<Type>)> = Vec::new();
        for (_, at) in &forwarded {
            if bounds.iter().any(|(source, _)| source == at) {
                continue;
            }
            let parameter = self
                .env
                .signature
                .generics
                .iter()
                .find(|parameter| parameter.at == *at)?;
            bounds.push((*at, declared_value_types(parameter)?));
        }
        let trials = combinations(&bounds);
        // Keep the extra combination that signals overflow. The caller
        // checks the shared trial budget before using any of these choices.
        if trials.is_empty() {
            return None;
        }
        Some(
            trials
                .into_iter()
                .map(|trial| {
                    forwarded
                        .iter()
                        .filter_map(|(slot, at)| {
                            let (_, ty) = trial.iter().find(|(source, _)| source == at)?;
                            Some((*slot, ty.clone()))
                        })
                        .chain(computed.iter().cloned())
                        .collect()
                })
                .collect(),
        )
    }

    /// GEN-7c: the value parameters of the body that `generics` pass on as they
    /// are, each once. Empty where one is given only as a part of an expression.
    pub(super) fn values_passed_on(&self, generics: &[Argument]) -> Vec<Location> {
        let own = self.env.generic_locations();
        let mut passed = Vec::new();
        for argument in generics {
            let Argument::Constant(constant) = argument else {
                continue;
            };
            if !constant.value.names_one_of(&own) {
                continue;
            }
            match forwarded_parameter(argument) {
                Some(at) if passed.contains(&at) => {}
                Some(at) => passed.push(at),
                None => return Vec::new(),
            }
        }
        passed
    }

    /// GEN-7c, GEN-13b: `trials` of the types of the values passed on, by the
    /// positions in `generics` at which each is given.
    pub(super) fn linked_type_trials(
        &self,
        generics: &[Argument],
        trials: Option<Vec<Vec<(Location, Type)>>>,
    ) -> Option<Vec<Vec<(usize, Type)>>> {
        let by_slot = |trial: Vec<(Location, Type)>| {
            let slots = generics.iter().enumerate();
            slots
                .filter_map(|(slot, argument)| {
                    let at = forwarded_parameter(argument)?;
                    let (_, ty) = trial.iter().find(|(of, _)| *of == at)?;
                    Some((slot, ty.clone()))
                })
                .collect()
        };
        let trials: Vec<_> = trials?.into_iter().map(by_slot).collect();
        (!trials.is_empty()).then_some(trials)
    }

    /// Ordinary parameters that supply a reflected member's stated type
    /// or key. Their memberships also constrain a call using that member
    /// (GEN-3, GEN-7, GEN-17).
    pub(in crate::values) fn stated_member_dependencies(
        &self,
        types: &[&Type],
        values: &[Location],
    ) -> Vec<Location> {
        let bounds = self.stated_pack_members();
        if bounds.is_empty() {
            return Vec::new();
        }
        let ordinary: Vec<_> = self
            .env
            .signature
            .generics
            .iter()
            .map(|slot| slot.at)
            .filter(|at| types.iter().any(|ty| mentions(ty, &[*at])))
            .collect();
        let (_, keys) = self.stated_member_keys(types, &ordinary, values, &bounds, &|_| None);
        let used: Vec<_> = bounds
            .iter()
            .filter(|member| {
                keys.iter().any(|MemberKey { pack, key, .. }| {
                    *pack == member.pack
                        && match &member.key {
                            StatedPackKey::One(stated) => {
                                stated.value.same(&key.value) != Some(false)
                            }
                            StatedPackKey::Every(_) => true,
                        }
                })
            })
            .collect();
        self.env.signature
            .generics
            .iter()
            .map(|generic| generic.at)
            .filter(|at| {
                let one = &[*at];
                used.iter().any(|member| {
                    member.types.values().iter().any(|ty| mentions(ty, one))
                        || matches!(&member.key, StatedPackKey::One(key) if key.value.names_one_of(one))
                })
            })
            .collect()
    }

    /// The keys read by this call come first. Also include keys whose stated
    /// bounds can exclude an ordinary argument, so all parameters bounded
    /// through that same key participate in the trial.
    fn stated_member_keys(
        &self,
        types: &[&Type],
        ordinary: &[Location],
        values: &[Location],
        bounds: &[StatedPackMember],
        constant_at: &impl Fn(Location) -> Option<ConstantValue>,
    ) -> (usize, Vec<MemberKey>) {
        let remember = |keys: &mut Vec<MemberKey>, pack, key: &Constant, by_position| {
            let value = key.value.substituted(constant_at);
            if let Some(known) = keys
                .iter_mut()
                .find(|known| known.pack == pack && known.key.value.same(&value) == Some(true))
            {
                // GEN-17a: a known integer key also identifies its position.
                known.by_position &= by_position;
            } else {
                keys.push(MemberKey {
                    pack,
                    key: Constant {
                        text: key.text.clone(),
                        value,
                    },
                    by_position,
                });
            }
        };
        let keys = RefCell::new(Vec::new());
        for ty in types {
            ty.any_part(
                &|part| {
                    if let Type::PackMember {
                        pack,
                        key,
                        by_position,
                        ..
                    } = part
                        && self
                            .env
                            .signature
                            .generics
                            .iter()
                            .any(|slot| slot.at == *pack)
                    {
                        remember(&mut keys.borrow_mut(), *pack, key, *by_position);
                    }
                    false
                },
                &|_| false,
            );
        }
        let mut keys = keys.into_inner();
        let used = keys.len();
        // A named key in the declaration can rule out an ordinary binding
        // even if the call uses just that parameter. An each alone promises
        // no key: an empty pack satisfies it as well.
        for bound in bounds {
            let binds_type = bound.types.values().iter().any(|ty| mentions(ty, ordinary));
            match &bound.key {
                StatedPackKey::One(key) if binds_type || key.value.names_one_of(values) => {
                    remember(&mut keys, bound.pack, key, false);
                }
                StatedPackKey::Every(_) if binds_type => {
                    for named in bounds {
                        if named.pack == bound.pack
                            && let StatedPackKey::One(key) = &named.key
                        {
                            remember(&mut keys, named.pack, key, false);
                        }
                    }
                }
                _ => {}
            }
        }
        (used, keys)
    }

    /// The finite choices a body states for the reflected members a
    /// call uses. Keep the key as well as the pack (GEN-3, GEN-7, GEN-17).
    /// None means the given ordinary bindings contradict a member's bounds.
    pub(in crate::values) fn stated_member_choices(
        &self,
        types: &[&Type],
        given: &[(Location, &Argument)],
        relevant: &[Location],
        values: &[Location],
        domains: &FiniteDomains,
    ) -> Option<Vec<MemberChoices>> {
        let mut bounds = self.stated_pack_members();
        domains.add_member_bounds(&mut bounds, given, relevant)?;
        if bounds.is_empty() {
            return Some(Vec::new());
        }
        let constant_at = |at| match given.iter().find(|(declared, _)| *declared == at)?.1 {
            Argument::Constant(constant) => Some(constant.value.clone()),
            Argument::Type(_) | Argument::NoResult => None,
        };
        let (used, keys) = self.stated_member_keys(types, relevant, values, &bounds, &constant_at);
        let predicates = self
            .env
            .declaration
            .stated_condition(self.env.program)
            .map(|condition| self.pack_predicates(&condition))
            .unwrap_or_default();
        let mut choices = Vec::new();
        for (
            index,
            MemberKey {
                pack,
                key,
                by_position,
            },
        ) in keys.into_iter().enumerate()
        {
            let matching = bounds
                .iter()
                .filter(|member| {
                    member.pack == pack
                        && match &member.key {
                            StatedPackKey::One(stated) => {
                                stated.value.substituted(&constant_at).same(&key.value)
                                    == Some(true)
                            }
                            StatedPackKey::Every(_) => {
                                self.bounds_key(member, given, &key, by_position)
                            }
                        }
                })
                .map(|member| {
                    member
                        .types
                        .values()
                        .iter()
                        .map(|ty| {
                            let ty = substitute_within(ty, given);
                            match member.key {
                                StatedPackKey::One(_) => ty,
                                StatedPackKey::Every(bound) => substitute_within(
                                    &ty,
                                    &[(bound, &Argument::Constant(key.clone()))],
                                ),
                            }
                        })
                        .collect()
                })
                .collect();
            let mut types = self.intersect_member_bounds(matching)?;
            if !types.is_empty() {
                for predicate in predicates.iter().filter(|predicate| predicate.pack == pack) {
                    types.retain(|ty| predicate.admits(self, given, &key, by_position, ty));
                    if types.is_empty() {
                        return None;
                    }
                }
            }
            // Unused keys establish reachability only. Multiplying by their
            // possible types would repeat the same check of this call.
            if index < used && !types.is_empty() {
                choices.push(((pack, key), types));
            }
        }
        Some(choices)
    }

    /// Intersect all positive bounds stated for one reflected pack member
    /// regardless of conjunction order (GEN-3, GEN-7, GEN-10). Concrete
    /// bounds narrow the candidate set before open ones; open bounds never
    /// discard a type that an unresolved normalizing or open form can later
    /// become. An open type common to every bound is sufficient only if
    /// the remaining alternatives cannot supply another member type.
    /// An unproved member supplies no choices. Disjoint concrete bounds
    /// rule out this ordinary binding entirely.
    fn intersect_member_bounds(&self, bounds: Vec<Vec<Type>>) -> Option<Vec<Type>> {
        let is_concrete = |ty: &Type| {
            whole(ty)
                && !ty.any_part(
                    &|part| {
                        matches!(part, Type::Parameter { .. } | Type::PackMember { .. })
                            || matches!(
                                part,
                                Type::Function(template) if template.named_pack.is_some()
                            )
                    },
                    &|constant| constant.value.key().is_none(),
                )
        };
        let (mut closed, open): (Vec<Vec<Type>>, Vec<Vec<Type>>) = bounds
            .into_iter()
            .partition(|set| set.iter().all(is_concrete));
        let (base, closed_rest, open_rest) = if !closed.is_empty() {
            let first = closed.remove(0);
            // Only a definite mismatch excludes a trial. Equality can also
            // return unknown, which supplies no proof either way.
            if first.iter().all(|ty| {
                closed
                    .iter()
                    .any(|set| set.iter().all(|other| same_type(ty, other) == Some(false)))
            }) {
                return None;
            }
            (first, closed, open)
        } else if !open.is_empty() {
            // GEN-3, GEN-7: {T, str} and {T, f64} imply T even if T
            // itself becomes str or f64. Consider a member outside the
            // common alternatives: it must occur in every remaining set.
            let common: Vec<_> = open[0]
                .iter()
                .filter(|ty| {
                    open.iter()
                        .all(|set| set.iter().any(|other| same_type(ty, other) == Some(true)))
                })
                .cloned()
                .collect();
            let remaining: Vec<Vec<_>> = open
                .iter()
                .map(|set| {
                    set.iter()
                        .filter(|ty| {
                            !common
                                .iter()
                                .any(|known| same_type(ty, known) == Some(true))
                        })
                        .collect()
                })
                .collect();
            let exhausted = remaining.iter().any(|set| {
                set.iter().all(|ty| {
                    is_concrete(ty)
                        && remaining.iter().any(|other| {
                            other.iter().all(|candidate| {
                                same_type(ty, candidate) == Some(false)
                                    && (is_concrete(candidate)
                                        || !self.types_may_meet(ty, candidate))
                            })
                        })
                })
            });
            if !exhausted {
                return Some(Vec::new());
            }
            (common, Vec::new(), Vec::new())
        } else {
            return Some(Vec::new());
        };
        let mut intersected = Vec::new();
        for ty in base {
            if closed_rest.iter().all(|other| {
                other
                    .iter()
                    .any(|candidate| same_type(&ty, candidate) == Some(true))
            }) && open_rest.iter().all(|other| {
                other
                    .iter()
                    .any(|candidate| self.types_may_meet(&ty, candidate))
            }) && !intersected
                .iter()
                .any(|existing| same_type(existing, &ty) == Some(true))
            {
                intersected.push(ty);
            }
        }
        Some(intersected)
    }

    /// [`identity::types_may_meet`], a pack being one of the enclosing generics
    /// or a parameter not found among them.
    pub(super) fn types_may_meet(&self, left: &Type, right: &Type) -> bool {
        let is_pack = |at: Location| {
            let generics = &self.env.signature.generics;
            (generics.iter().find(|generic| generic.at == at))
                .is_none_or(|generic| matches!(generic.kind, GenericKind::Pack { .. }))
        };
        identity::types_may_meet(left, right, &is_pack)
    }

    /// A positive membership of a named member in a finite set of types.
    pub(super) fn stated_member_membership(
        &self,
        relation: &SourceUse,
    ) -> Option<StatedPackMember> {
        let (member, set) = relation.predicate_pair()?;
        if !set.constraint_set() {
            return None;
        }
        let Type::PackMember { pack, key, .. } = self.env.written_of(member.owner, member.used)?
        else {
            return None;
        };
        let types: Vec<_> = set
            .parts()
            .map(|item| {
                let ty = self.env.written_of(item.owner, item.used)?;
                (whole(ty) && !ty.any_part(&|ty| matches!(ty, Type::PackMember { .. }), &|_| false))
                    .then(|| (*ty).clone())
            })
            .collect::<Option<_>>()?;
        (!types.is_empty()).then_some(StatedPackMember {
            pack: *pack,
            key: StatedPackKey::One(key.clone()),
            types: StatedMemberTypes::Alternatives(types),
            unless: Vec::new(),
        })
    }
}

/// GEN-7c, condition 2: the types that the declaration of a value parameter
/// leaves for its value. `None` where it writes none that is known.
pub(super) fn declared_value_types(parameter: &GenericParameter) -> Option<Vec<Type>> {
    let GenericKind::Value(mark) = &parameter.kind else {
        return None;
    };
    Some(match &parameter.stated_types {
        Some(types) if *mark == Type::Unknown => types.clone(),
        _ if !plain_value_type(mark) && !constants::known_list(mark) => return None,
        Some(types) => types
            .iter()
            .filter(|ty| same_type(ty, mark) == Some(true))
            .cloned()
            .collect(),
        None => vec![mark.clone()],
    })
}

/// A pack and key paired with the member types admitted for this trial.
pub(super) type MemberChoices = ((Location, Constant), Vec<Type>);

/// A reflected member type stated by a positive requirement (GEN-17).
pub(super) struct StatedPackMember {
    /// The type pack, by the site that declares it.
    pub(super) pack: Location,
    /// The member the requirement speaks of.
    pub(super) key: StatedPackKey,
    /// What it says the member's type is.
    pub(super) types: StatedMemberTypes,
    /// What the `each` asks of a key instead, `k == 0` of
    /// `k == 0 || Us[k] == str`. The bound is of the keys that fail them all.
    pub(super) unless: Vec<PackPredicate>,
}

/// What a requirement says a pack member's type is (GEN-3).
pub(super) enum StatedMemberTypes {
    /// This type, by `==`.
    Equal(Type),
    /// One of these, by `in`.
    Alternatives(Vec<Type>),
}

impl StatedMemberTypes {
    /// The types admitted, one or more.
    pub(super) fn values(&self) -> &[Type] {
        match self {
            Self::Equal(ty) => std::slice::from_ref(ty),
            Self::Alternatives(types) => types,
        }
    }
}

/// One declared key, or the key parameter of a universal requirement.
pub(super) enum StatedPackKey {
    /// The member under this key.
    One(Constant),
    /// Each member: the site that declares the quantified key.
    Every(Location),
}
