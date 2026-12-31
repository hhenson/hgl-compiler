//! The types that a `requires` says are one type while they still name open
//! parameters (GEN-3b.5, GEN-7d.1), for the conversions of a generic body.
//!
//! `P == T? && P == list<U> && Q == P` puts `P`, `Q`, `T?` and `list<U>` in
//! one class. The checks of a `requires` give the written equalities and ask
//! the classes what they rule out. The state of the body being read holds
//! them for its conversions, so this stands below both.

use crate::declared::{same_type, types_may_meet};
use crate::substitution::{strip_null_where_resolved, substitute_within};
use crate::type_facts::{mentions, mentions_any};
use crate::types::{Argument, Type};
use hgl_diagnostics::Location;

/// One type for each parameter that the `requires` equates with some, still
/// written with other parameters. `P == T? && P == U?` has two such readings,
/// and both hold of every instance.
pub(super) type Reading = Vec<(Location, Argument)>;

/// Types that are one type in every instance.
#[derive(Debug, Clone, Default, PartialEq)]
struct EqualClass {
    /// The parameters among them. The first stands for the others.
    names: Vec<(Location, String)>,
    /// The rest, in the order written, each with a class's first parameter in
    /// place of its others.
    types: Vec<Type>,
}

impl EqualClass {
    fn has(&self, ty: &Type) -> bool {
        match ty {
            Type::Parameter { at, .. } if self.names.iter().any(|(own, _)| own == at) => true,
            _ => (self.types.iter()).any(|own| same_type(own, ty) == Some(true)),
        }
    }
}

/// The classes of one declaration. Two classes have no type in common.
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct EqualTypes {
    classes: Vec<EqualClass>,
}

impl EqualTypes {
    /// The classes that follow from the pairs in `equal`, for the parameters
    /// in `slots`. `None` where no types satisfy them all (GEN-3b.5).
    ///
    /// TYPE-3: generic applications are invariant, so `list<T> == list<U>`
    /// also says `T == U`. A `?`, an `atomic` and a `delta` can come to the
    /// same type for two payloads, and say nothing of them.
    pub(super) fn of(
        equal: Vec<(Type, Type)>,
        slots: &[(Location, &str)],
        is_pack: &dyn Fn(Location) -> bool,
    ) -> Option<Self> {
        let mut known = Self::default();
        for (left, right) in equal {
            known.add(left, right, slots);
        }
        // Each pass adds only parts of the types that are written, so that
        // the passes come to an end.
        loop {
            known.settle(slots);
            let mut parts = Vec::new();
            for class in &known.classes {
                for (index, right) in class.types.iter().enumerate() {
                    for left in &class.types[..index] {
                        if !types_may_meet(left, right, is_pack) {
                            return None;
                        }
                        parts.extend(equal_parts(left, right, is_pack));
                    }
                }
            }
            parts.retain(|(left, right)| !known.equates(left, right));
            if parts.is_empty() {
                return Some(known);
            }
            for (left, right) in parts {
                known.add(left, right, slots);
            }
        }
    }

    /// Adds a class of two types, for [`Self::settle`] to join with others.
    fn add(&mut self, left: Type, right: Type, slots: &[(Location, &str)]) {
        let mut class = EqualClass::default();
        for ty in [left, right] {
            match ty {
                Type::Parameter { at, name } if slots.iter().any(|(slot, _)| *slot == at) => {
                    class.names.push((at, name));
                }
                ty => class.types.push(ty),
            }
        }
        self.classes.push(class);
    }

    /// Joins the classes that have a type in common, until none do.
    fn settle(&mut self, slots: &[(Location, &str)]) {
        loop {
            let mut joined: Vec<EqualClass> = Vec::new();
            let before = self.classes.len();
            for class in std::mem::take(&mut self.classes) {
                let shares = |other: &EqualClass| {
                    (class.names.iter()).any(|(at, _)| other.names.iter().any(|(own, _)| own == at))
                        || class.types.iter().any(|ty| other.has(ty))
                };
                if let Some(other) = joined.iter_mut().find(|other| shares(other)) {
                    other.names.extend(class.names);
                    other.types.extend(class.types);
                } else {
                    joined.push(class);
                }
            }
            for class in &mut joined {
                // The first parameter declared stands for the class.
                let order = |at| slots.iter().position(|(slot, _)| *slot == at);
                class.names.sort_by_key(|(at, _)| order(*at));
                class.names.dedup_by_key(|(at, _)| *at);
            }
            self.classes = joined;
            let mut changed = false;
            for index in 0..self.classes.len() {
                let mut types: Vec<Type> = Vec::new();
                for ty in &self.classes[index].types {
                    let read = self.canonical(ty);
                    changed |= same_type(&read, ty) != Some(true);
                    if !(types.iter()).any(|own| same_type(own, &read) == Some(true)) {
                        types.push(read);
                    }
                }
                self.classes[index].types = types;
            }
            if !changed && self.classes.len() == before {
                return;
            }
        }
    }

    /// `ty` with the parameter that stands for each class in place.
    fn canonical(&self, ty: &Type) -> Type {
        let mut map = Vec::new();
        for class in &self.classes {
            if let [(first, name), others @ ..] = class.names.as_slice() {
                let first = Argument::Type(Type::Parameter {
                    name: name.clone(),
                    at: *first,
                });
                map.extend(others.iter().map(|(at, _)| (*at, first.clone())));
            }
        }
        let map: Vec<_> = map.iter().map(|(at, given)| (*at, given)).collect();
        strip_null_where_resolved(substitute_within(ty, &map))
    }

    /// Whether `left` and `right` are one type by what is equated.
    pub(super) fn equates(&self, left: &Type, right: &Type) -> bool {
        let (left, right) = (self.canonical(left), self.canonical(right));
        same_type(&left, &right) == Some(true)
            || (self.classes.iter()).any(|class| class.has(&left) && class.has(&right))
    }

    /// Whether the types in `listed`, the choices of one parameter or
    /// another, leave each class one that it can be: `P == T? && P in
    /// {list<i64>}` leaves none (GEN-3b.5).
    pub(super) fn admit(
        &self,
        listed: impl Fn(Location) -> Option<Vec<Argument>>,
        is_pack: &dyn Fn(Location) -> bool,
    ) -> bool {
        let meet = |left: &Argument, right: &Argument| match (left, right) {
            (Argument::Type(left), Argument::Type(right)) => types_may_meet(left, right, is_pack),
            _ => true,
        };
        self.classes.iter().all(|class| {
            let Some((first, _)) = class.names.first() else {
                return true;
            };
            // Each reading resolves the parameters inside a type as well.
            let equal: Vec<Argument> = (self.readings(&[*first]).into_iter().flatten())
                .filter_map(|(at, given)| (at == *first).then_some(given))
                .collect();
            let apart = (equal.iter().enumerate())
                .any(|(index, left)| equal[..index].iter().any(|right| !meet(left, right)));
            let lists: Vec<_> = (class.names.iter())
                .filter_map(|(at, _)| listed(*at))
                .collect();
            let left = lists.first().is_none_or(|choices| {
                choices.iter().any(|choice| {
                    equal.iter().all(|ty| meet(choice, ty))
                        && lists[1..]
                            .iter()
                            .all(|other| other.iter().any(|ty| meet(choice, ty)))
                })
            });
            !apart && left
        })
    }

    /// The parameters that some equality names.
    pub(super) fn names(&self) -> impl Iterator<Item = Location> + '_ {
        (self.classes.iter()).flat_map(|class| class.names.iter().map(|(at, _)| *at))
    }

    /// Each way to put an equal type for the parameters in `named`, and for
    /// those that such a type names in turn. No other equality counts towards
    /// the limit on what is tried; past it there is no reading, which proves
    /// nothing.
    pub(super) fn readings(&self, named: &[Location]) -> Vec<Reading> {
        // The classes reached, those that a type of a reached one names too.
        let mut reached: Vec<usize> = Vec::new();
        let mut waiting: Vec<usize> = (self.classes.iter().enumerate())
            .filter(|(_, class)| class.names.iter().any(|(at, _)| named.contains(at)))
            .map(|(index, _)| index)
            .collect();
        while let Some(index) = waiting.pop() {
            if reached.contains(&index) {
                continue;
            }
            reached.push(index);
            let types = &self.classes[index].types;
            waiting.extend(
                (self.classes.iter().enumerate()).filter_map(|(other, class)| {
                    let (first, _) = class.names.first()?;
                    types
                        .iter()
                        .any(|ty| mentions(ty, &[*first]))
                        .then_some(other)
                }),
            );
        }
        if reached.is_empty() {
            return Vec::new();
        }
        reached.sort_unstable();
        let choices: Vec<(usize, Vec<Argument>)> = (reached.iter().enumerate())
            .map(|(slot, index)| {
                let types = self.classes[*index].types.iter();
                (slot, types.cloned().map(Argument::Type).collect::<Vec<_>>())
            })
            .filter(|(_, types)| !types.is_empty())
            .collect();
        let chosen = if choices.is_empty() {
            vec![Vec::new()]
        } else {
            combinations(&choices)
        };
        if chosen.len() > crate::INSTANCES {
            return Vec::new();
        }
        // A class is reached by a parameter, so that each has a first one.
        let locations: Vec<_> = (reached.iter())
            .filter_map(|index| Some(self.classes[*index].names.first()?.0))
            .collect();
        let read = |choice: Vec<(usize, Argument)>| {
            let mut shapes = vec![None; reached.len()];
            for (slot, ty) in choice {
                shapes[slot] = Some(ty);
            }
            resolve_nested_shapes(&locations, &mut shapes);
            let mut reading = Reading::new();
            for (index, shape) in reached.iter().zip(shapes) {
                let names = &self.classes[*index].names;
                let (first, name) = &names[0];
                let given = shape.clone().unwrap_or_else(|| {
                    Argument::Type(Type::Parameter {
                        name: name.clone(),
                        at: *first,
                    })
                });
                for (at, _) in names {
                    if shape.is_some() || at != first {
                        reading.push((*at, given.clone()));
                    }
                }
            }
            reading
        };
        chosen.into_iter().map(read).collect()
    }
}

/// The parts of two equal types that are then equal too (TYPE-3). None for a
/// form that can come to another, and for one with a type pack, whose
/// arguments do not stand one for one.
fn equal_parts(left: &Type, right: &Type, is_pack: &dyn Fn(Location) -> bool) -> Vec<(Type, Type)> {
    let one_for_one = |ty: &Type| match ty {
        Type::Parameter { at, .. } => !is_pack(*at),
        Type::Expansion { .. } => false,
        _ => true,
    };
    let mut parts: Vec<(&Type, &Type)> = Vec::new();
    match (left, right) {
        (Type::List { element: left, .. }, Type::List { element: right, .. })
        | (Type::Set(left), Type::Set(right)) => parts.push((left, right)),
        (
            Type::Dict { key, value },
            Type::Dict {
                key: other_key,
                value: other_value,
            },
        ) => parts.extend([(&**key, &**other_key), (&**value, &**other_value)]),
        (
            Type::Result { value, error },
            Type::Result {
                value: other_value,
                error: other_error,
            },
        ) => parts.extend([(&**value, &**other_value), (&**error, &**other_error)]),
        (Type::Tuple(left), Type::Tuple(right))
            if left.len() == right.len() && left.iter().chain(right).all(one_for_one) =>
        {
            parts.extend(left.iter().zip(right));
        }
        (
            Type::Named {
                module,
                declaration,
                arguments,
                ..
            },
            Type::Named {
                module: other_module,
                declaration: other_declaration,
                arguments: other_arguments,
                ..
            },
        ) if (module, declaration) == (other_module, other_declaration)
            && arguments.len() == other_arguments.len()
            && (arguments.iter().chain(other_arguments)).all(|argument| match argument {
                Argument::Type(ty) => one_for_one(ty),
                _ => true,
            }) =>
        {
            parts.extend(arguments.iter().zip(other_arguments).filter_map(|pair| {
                let (Argument::Type(left), Argument::Type(right)) = pair else {
                    return None;
                };
                Some((left, right))
            }));
        }
        _ => {}
    }
    (parts.into_iter())
        .map(|(left, right)| (left.clone(), right.clone()))
        .collect()
}

/// Every combination of the members of `memberships`, one member for
/// each generic parameter, each as an instance would give the
/// parameters: for `T in {i64, f64}` and `U in {str}`, `(i64, str)` and
/// `(f64, str)`. None where there is no membership.
pub(super) fn combinations<K: Clone, V: Clone>(memberships: &[(K, Vec<V>)]) -> Vec<Vec<(K, V)>> {
    if memberships.is_empty() {
        return Vec::new();
    }
    let mut all: Vec<Vec<(K, V)>> = vec![Vec::new()];
    for (at, members) in memberships {
        let mut next = Vec::new();
        for combination in &all {
            for member in members {
                let mut more = combination.clone();
                more.push((at.clone(), member.clone()));
                next.push(more);
                // Past the bound on instances there are too many to try.
                if next.len() > crate::INSTANCES {
                    return next;
                }
            }
        }
        all = next;
    }
    all
}

/// GEN-3c: substitute inner shapes before their enclosing patterns.
/// Only a slot with no remaining dependencies enters the queue. A cycle
/// thus keeps its written outer shapes without expanding recursively.
pub(super) fn resolve_nested_shapes(locations: &[Location], shapes: &mut [Option<Argument>]) {
    let mut dependents = vec![Vec::new(); shapes.len()];
    let mut needs = vec![Vec::new(); shapes.len()];
    let mut ready = Vec::new();
    for (slot, shape) in shapes.iter().enumerate() {
        let Some(Argument::Type(ty)) = shape else {
            continue;
        };
        if mentions_any(ty) {
            for (inner, at) in locations.iter().enumerate() {
                if shapes[inner].is_some() && mentions(ty, std::slice::from_ref(at)) {
                    needs[slot].push(inner);
                    dependents[inner].push(slot);
                }
            }
        }
        if needs[slot].is_empty() {
            ready.push(slot);
        }
    }
    let mut remaining: Vec<_> = needs.iter().map(Vec::len).collect();
    while let Some(inner) = ready.pop() {
        for &slot in &dependents[inner] {
            remaining[slot] -= 1;
            if remaining[slot] == 0
                && let Some(Argument::Type(ty)) = &shapes[slot]
            {
                let map: Vec<_> = needs[slot]
                    .iter()
                    .filter_map(|&i| Some((locations[i], shapes[i].as_ref()?)))
                    .collect();
                let resolved = strip_null_where_resolved(substitute_within(ty, &map));
                shapes[slot] = Some(Argument::Type(resolved));
                ready.push(slot);
            }
        }
    }
}
