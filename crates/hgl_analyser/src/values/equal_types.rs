//! The types that a `requires` says are one type while they still name open
//! parameters (GEN-3b.5, GEN-7d.1), for the conversions of a generic body.
//!
//! `P == T? && P == list<U> && Q == P` puts `P`, `Q`, `T?` and `list<U>` in
//! one class. A size or a value argument in such a type is followed the same
//! way: `P == list<U, N> && P == list<U, M>` says `N == M`. The checks of a
//! `requires` give the written equalities and ask the classes what they rule
//! out. The state of the body being read holds them for its conversions, so
//! this stands below both.

use crate::constant::contains_unknown;
use crate::declared::{lone_parameter, same_type, types_may_meet};
use crate::substitution::{WEIGHT, placed, stored_weight, strip_null_where_resolved};
use crate::type_facts::mentions;
use crate::types::{Argument, Constant, Type};
use hgl_diagnostics::Location;

/// One type, or one value, for each parameter that the `requires` equates
/// with some, still written with other parameters. `P == T? && P == U?` has
/// two such readings, and both hold of every instance.
pub(super) type Reading = Vec<(Location, Argument)>;

/// The parameters whose equalities are followed, and what tells a type pack.
pub(super) struct Slots<'a> {
    /// Each parameter where it is declared, as the argument that names it. A
    /// value parameter stands here only where `==` holds of one constant
    /// alone (GEN-3c, condition 4), which leaves out an `f64`.
    pub(super) parameters: Vec<(Location, Argument)>,
    pub(super) is_pack: &'a dyn Fn(Location) -> bool,
}

impl Slots<'_> {
    fn position(&self, at: Location) -> Option<usize> {
        self.parameters.iter().position(|(slot, _)| *slot == at)
    }

    /// Where the parameter is declared that `argument` is, one of these.
    fn own(&self, argument: &Argument) -> Option<Location> {
        lone_parameter(argument).filter(|at| self.position(*at).is_some())
    }

    /// Whether some instance may make the two the same.
    fn meet(&self, left: &Argument, right: &Argument) -> bool {
        match (left, right) {
            (Argument::Type(left), Argument::Type(right)) => {
                types_may_meet(left, right, self.is_pack)
            }
            (Argument::Constant(left), Argument::Constant(right)) => {
                left.value.same(&right.value) != Some(false)
            }
            _ => true,
        }
    }
}

/// Whether `argument` is known all the way down. A substitution that would
/// make too large a type gives an unknown one, which agrees with any other
/// (GEN-13d), and so is no evidence of what a type is.
fn known(argument: &Argument) -> bool {
    match argument {
        Argument::Type(ty) => !ty.any_part(
            &|part| matches!(part, Type::Unknown | Type::Hole),
            &|constant| contains_unknown(&constant.value),
        ),
        Argument::Constant(constant) => !contains_unknown(&constant.value),
        Argument::NoResult => true,
    }
}

/// Whether `argument` names the parameter declared at `at`.
fn names(argument: &Argument, at: Location) -> bool {
    match argument {
        Argument::Type(ty) => mentions(ty, &[at]),
        Argument::Constant(constant) => constant.value.names_one_of(&[at]),
        Argument::NoResult => false,
    }
}

/// `argument` with what `map` gives for each parameter in its place.
fn put_in_place(argument: &Argument, map: &[(Location, &Argument)]) -> Argument {
    match placed(argument, map) {
        Argument::Type(ty) => Argument::Type(strip_null_where_resolved(ty)),
        other => other,
    }
}

/// Whether two arguments are known to be one type, or one constant.
fn same(left: &Argument, right: &Argument) -> bool {
    known(left)
        && known(right)
        && match (left, right) {
            (Argument::Type(left), Argument::Type(right)) => same_type(left, right) == Some(true),
            (Argument::Constant(left), Argument::Constant(right)) => {
                left.value.same(&right.value) == Some(true)
            }
            _ => false,
        }
}

/// Types, or values, that are one in every instance.
#[derive(Debug, Clone, Default, PartialEq)]
struct EqualClass {
    /// The parameters among them, each as the argument that names it. The
    /// first stands for the others.
    names: Vec<(Location, Argument)>,
    /// The rest, in the order written, each with a class's first parameter in
    /// place of its others.
    others: Vec<Argument>,
}

impl EqualClass {
    // Without a chosen shape the first parameter represents the others.
    fn bind_names(
        &self,
        shape: Option<&Argument>,
        include: impl Fn(&Location) -> bool,
        reading: &mut Reading,
    ) {
        let Some((first, own)) = self.names.first() else {
            return;
        };
        let given = shape.unwrap_or(own);
        for (at, _) in &self.names {
            if include(at) && (shape.is_some() || at != first) {
                reading.push((*at, given.clone()));
            }
        }
    }

    fn has(&self, argument: &Argument) -> bool {
        lone_parameter(argument).is_some_and(|at| self.names.iter().any(|(own, _)| *own == at))
            || self.others.iter().any(|own| same(own, argument))
    }
}

/// The classes of one declaration. Two classes have no member in common.
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct EqualTypes {
    classes: Vec<EqualClass>,
}

impl EqualTypes {
    /// The classes that follow from the pairs in `equal`. `None` where nothing
    /// satisfies them all (GEN-3b.5).
    ///
    /// TYPE-3, TYPE-10: generic applications are invariant and a size is part
    /// of a type, so `list<T, N> == list<U, M>` also says `T == U` and
    /// `N == M`. A `?`, an `atomic` and a `delta` can come to the same type
    /// for two payloads, and say nothing of them.
    pub(super) fn of(equal: Vec<(Argument, Argument)>, slots: &Slots<'_>) -> Option<Self> {
        let mut classes = Self::default();
        for pair in equal {
            classes.add(pair, slots);
        }
        // Each pass adds only parts of the types that are written, so that
        // the passes come to an end.
        loop {
            classes.settle(slots);
            let mut parts = Vec::new();
            for class in &classes.classes {
                for (index, right) in class.others.iter().enumerate() {
                    for left in &class.others[..index] {
                        if !slots.meet(left, right) {
                            return None;
                        }
                        if let (Argument::Type(left), Argument::Type(right)) = (left, right) {
                            parts.extend(equal_parts(left, right, slots));
                        }
                    }
                }
            }
            // One that is not told to be itself would be added for ever.
            parts.retain(|(left, right)| {
                same(left, left) && same(right, right) && !classes.equates(left, right)
            });
            if parts.is_empty() {
                return Some(classes);
            }
            for pair in parts {
                classes.add(pair, slots);
            }
        }
    }

    /// Adds a class of two members, for [`Self::settle`] to join with others.
    fn add(&mut self, (left, right): (Argument, Argument), slots: &Slots<'_>) {
        let mut class = EqualClass::default();
        for argument in [left, right] {
            match slots.own(&argument) {
                Some(at) => class.names.push((at, argument)),
                None => class.others.push(argument),
            }
        }
        self.classes.push(class);
    }

    /// Joins the classes that have a member in common, until none do.
    fn settle(&mut self, slots: &Slots<'_>) {
        loop {
            let mut joined: Vec<EqualClass> = Vec::new();
            let before = self.classes.len();
            for class in std::mem::take(&mut self.classes) {
                let shares = |other: &EqualClass| {
                    (class.names.iter()).any(|(at, _)| other.names.iter().any(|(own, _)| own == at))
                        || class.others.iter().any(|argument| other.has(argument))
                };
                if let Some(other) = joined.iter_mut().find(|other| shares(other)) {
                    other.names.extend(class.names);
                    other.others.extend(class.others);
                } else {
                    joined.push(class);
                }
            }
            for class in &mut joined {
                // The first parameter declared stands for the class.
                class.names.sort_by_key(|(at, _)| slots.position(*at));
                class.names.dedup_by_key(|(at, _)| *at);
            }
            self.classes = joined;
            let mut changed = false;
            for index in 0..self.classes.len() {
                let mut written: Vec<Argument> = Vec::new();
                for argument in &self.classes[index].others {
                    let read = self.canonical(argument);
                    changed |= read != *argument && !same(&read, argument);
                    if !written.iter().any(|own| same(own, &read)) {
                        written.push(read);
                    }
                }
                self.classes[index].others = written;
            }
            if !changed && self.classes.len() == before {
                return;
            }
        }
    }

    /// `argument` with the parameter that stands for each class in place. It
    /// stays as it is where that would be too large to make.
    fn canonical(&self, argument: &Argument) -> Argument {
        let map: Vec<_> = (self.classes.iter())
            .filter_map(|class| class.names.split_first())
            .flat_map(|((_, first), others)| others.iter().map(move |(at, _)| (*at, first)))
            .collect();
        let read = put_in_place(argument, &map);
        if known(&read) { read } else { argument.clone() }
    }

    /// Whether `left` and `right` are one type, or one value, by what is
    /// equated. What is not known is neither.
    pub(super) fn equates(&self, left: &Argument, right: &Argument) -> bool {
        let (left, right) = (self.canonical(left), self.canonical(right));
        same(&left, &right)
            || (self.classes.iter()).any(|class| class.has(&left) && class.has(&right))
    }

    /// Whether what `listed` gives, the choices of a parameter, leaves each
    /// class one that it can be: `P == T? && P in {list<i64>}` leaves none
    /// (GEN-3b.5).
    pub(super) fn admit(
        &self,
        listed: impl Fn(Location) -> Option<Vec<Argument>>,
        slots: &Slots<'_>,
    ) -> bool {
        self.classes.iter().all(|class| {
            let Some((first, _)) = class.names.first() else {
                return true;
            };
            // Each reading resolves the parameters inside a type as well.
            let mut equal = Vec::new();
            for (at, given) in self.readings(vec![*first]).flatten() {
                if at != *first || equal.contains(&given) {
                    continue;
                }
                if equal.iter().any(|other| !slots.meet(&given, other)) {
                    return false;
                }
                equal.push(given);
            }
            let lists: Vec<_> = (class.names.iter())
                .filter_map(|(at, _)| listed(*at))
                .collect();
            lists.first().is_none_or(|choices| {
                choices.iter().any(|choice| {
                    equal.iter().all(|other| slots.meet(choice, other))
                        && (lists[1..].iter())
                            .all(|list| list.iter().any(|other| slots.meet(choice, other)))
                })
            })
        })
    }

    /// The parameters that some equality names.
    fn names(&self) -> impl Iterator<Item = Location> + '_ {
        (self.classes.iter()).flat_map(|class| class.names.iter().map(|(at, _)| *at))
    }

    /// GEN-6d.1: one substitution for each name whose class supplies a
    /// shape or an earlier name. The result check composes these together.
    pub(super) fn result_bindings(&self) -> Reading {
        let mut bindings = Vec::new();
        for class in &self.classes {
            class.bind_names(class.others.first(), |_| true, &mut bindings);
        }
        bindings
    }

    /// GEN-6d.1, TYPE-14: B? and C? can denote the same type without
    /// equating B and C. Keep whole forms together after substitution.
    pub(super) fn result_forms(&self, map: &[(Location, &Argument)]) -> Vec<Vec<Type>> {
        self.classes
            .iter()
            .filter(|class| class.others.len() > 1)
            .filter_map(|class| {
                let forms: Vec<_> = class
                    .others
                    .iter()
                    .filter_map(|arg| {
                        let Argument::Type(ty) = arg else { return None };
                        let ty = crate::substitution::substitute_within(ty, map);
                        matches!(ty, Type::Nullable(_) | Type::Atomic(_) | Type::Delta(_))
                            .then_some(ty)
                    })
                    .collect();
                (forms.len() > 1).then_some(forms)
            })
            .collect()
    }

    /// GEN-7d.1: project both sides together. A type can contain a long
    /// constant common to thousands of readings, so yield one at a time.
    pub(super) fn projections<const N: usize>(
        &self,
        types: [&Type; N],
    ) -> impl Iterator<Item = [Type; N]> {
        let named = self
            .names()
            .filter(|at| types.iter().any(|ty| mentions(ty, &[*at])))
            .collect();
        self.readings(named).map(move |reading| {
            let map: Vec<_> = reading.iter().map(|(at, given)| (*at, given)).collect();
            types.map(|ty| crate::substitution::substitute_within(ty, &map))
        })
    }

    /// Each way to put an equal type for the parameters in `named`, and for
    /// those that such a type names in turn. No other equality counts towards
    /// the limit on what is tried; past it there is no reading, which proves
    /// nothing.
    pub(super) fn readings(&self, named: Vec<Location>) -> impl Iterator<Item = Reading> {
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
            let written = &self.classes[index].others;
            waiting.extend(
                (self.classes.iter().enumerate()).filter_map(|(other, class)| {
                    let (first, _) = class.names.first()?;
                    (written.iter())
                        .any(|argument| names(argument, *first))
                        .then_some(other)
                }),
            );
        }
        reached.sort_unstable();
        // GEN-7d: count combinations with references. A long value common
        // to every choice need only be copied for one reading at a time.
        let choices: Vec<_> = (reached.iter().enumerate())
            .map(|(slot, index)| (slot, self.classes[*index].others.iter().collect::<Vec<_>>()))
            .filter(|(_, written)| !written.is_empty())
            .collect();
        let mut chosen = if choices.is_empty() && !reached.is_empty() {
            vec![Vec::new()]
        } else {
            combinations(&choices)
        };
        if chosen.len() > crate::INSTANCES {
            chosen.clear();
        }
        // A class is reached by a parameter, so that each has a first one.
        let locations: Vec<_> = (reached.iter())
            .filter_map(|index| Some(self.classes[*index].names.first()?.0))
            .collect();
        chosen.into_iter().map(move |choice| {
            let mut shapes = vec![None; reached.len()];
            for (slot, argument) in choice {
                shapes[slot] = Some(argument.clone());
            }
            resolve_nested_shapes(&locations, &mut shapes);
            let mut reading = Reading::new();
            for (index, shape) in reached.iter().zip(shapes) {
                // One too large to make says nothing of the parameter.
                self.classes[*index].bind_names(
                    shape.as_ref().filter(|arg| known(arg)),
                    |at| named.contains(at),
                    &mut reading,
                );
            }
            reading
        })
    }
}

/// The parts of two equal types that are then equal too (TYPE-3, TYPE-10,
/// GEN-13). None for a form that can come to another, and for one with a type
/// pack, whose arguments do not stand one for one. Of two constants that are
/// computed from parameters, neither a parameter itself, nothing is said.
fn equal_parts(left: &Type, right: &Type, slots: &Slots<'_>) -> Vec<(Argument, Argument)> {
    let one_for_one = |ty: &Type| match ty {
        Type::Parameter { at, .. } => !(slots.is_pack)(*at),
        Type::Expansion { .. } => false,
        _ => true,
    };
    let types = |left: &Type, right: &Type| {
        Some((Argument::Type(left.clone()), Argument::Type(right.clone())))
    };
    let constants = |left: &Constant, right: &Constant| {
        let pair = [left, right].map(|constant| Argument::Constant(constant.clone()));
        let followed = pair.iter().any(|argument| slots.own(argument).is_some());
        let [left, right] = pair;
        followed.then_some((left, right))
    };
    let parts = match (left, right) {
        (
            Type::List { element, size },
            Type::List {
                element: other_element,
                size: other_size,
            },
        ) => {
            let sizes = size.as_ref().zip(other_size.as_ref());
            vec![
                types(element, other_element),
                sizes.and_then(|(left, right)| constants(left, right)),
            ]
        }
        (Type::Set(left), Type::Set(right)) => vec![types(left, right)],
        (
            Type::Dict { key, value },
            Type::Dict {
                key: other_key,
                value: other_value,
            },
        ) => vec![types(key, other_key), types(value, other_value)],
        (
            Type::Result { value, error },
            Type::Result {
                value: other_value,
                error: other_error,
            },
        ) => vec![types(value, other_value), types(error, other_error)],
        // TYPE-11: a window that writes no minimum has its maximum for one.
        (
            Type::RollingWindow {
                value,
                maximum,
                minimum,
            },
            Type::RollingWindow {
                value: other_value,
                maximum: other_maximum,
                minimum: other_minimum,
            },
        ) => vec![
            types(value, other_value),
            constants(maximum, other_maximum),
            constants(
                minimum.as_ref().unwrap_or(maximum),
                other_minimum.as_ref().unwrap_or(other_maximum),
            ),
        ],
        (Type::Tuple(left), Type::Tuple(right))
            if left.len() == right.len() && left.iter().chain(right).all(one_for_one) =>
        {
            (left.iter().zip(right))
                .map(|(left, right)| types(left, right))
                .collect()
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
            (arguments.iter().zip(other_arguments))
                .map(|pair| match pair {
                    (Argument::Type(left), Argument::Type(right)) => types(left, right),
                    (Argument::Constant(left), Argument::Constant(right)) => constants(left, right),
                    _ => None,
                })
                .collect()
        }
        _ => Vec::new(),
    };
    parts.into_iter().flatten().collect()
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
        let Some(shape) = shape else {
            continue;
        };
        for (inner, at) in locations.iter().enumerate() {
            if shapes[inner].is_some() && names(shape, *at) {
                needs[slot].push(inner);
                dependents[inner].push(slot);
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
                && let Some(shape) = &shapes[slot]
            {
                let map: Vec<_> = needs[slot]
                    .iter()
                    .filter_map(|&i| Some((locations[i], shapes[i].as_ref()?)))
                    .collect();
                // GEN-7d, GEN-10: a single reading can double an expression
                // or text at every step. Bound the copies before making
                // them, including constants inside sizes and keys. Keep
                // the written equality when expansion would be too large.
                if stored_weight(shape, &map) <= WEIGHT {
                    let placed = put_in_place(shape, &map);
                    if !matches!(&placed, Argument::Constant(c) if crate::substitution::long_text(&c.value))
                    {
                        shapes[slot] = Some(placed);
                    }
                }
                ready.push(slot);
            }
        }
    }
}

/// A type with a short written argument that names a long text (#4989).
#[cfg(test)]
pub(super) fn text_tag(length: usize) -> Type {
    use crate::types::ConstantValue;
    Type::Named {
        name: "Tag".into(),
        module: 0,
        declaration: 0,
        widths: None,
        kind: crate::types::NamedKind::Struct,
        arguments: vec![Argument::Constant(Constant {
            text: "big".into(),
            value: ConstantValue::Str("x".repeat(length)),
        })],
    }
}

#[cfg(test)]
mod tests {
    //! Bounds on the readings used by finite admission and conversion.
    use super::*;
    use crate::hir::BinaryOperator;
    use crate::types::ConstantValue;
    use hgl_source::{SourceMap, Span};

    /// GEN-7d: asking for one projection must not also copy the common
    /// text into every remaining projection (#4989).
    #[test]
    fn projections_only_place_the_requested_reading() {
        use crate::substitution::MENTION_SCANS;

        let file = SourceMap::new().add("m.hgl", "P").unwrap();
        let at = Location::new(file, Span::new(0, 1));
        let parameter = Type::Parameter {
            name: "P".into(),
            at,
        };
        let class = EqualClass {
            names: vec![(at, Argument::Type(parameter.clone()))],
            others: [0, 1, 2, 3]
                .map(|n| Argument::Type(Type::Tuple(vec![Type::Signal; n])))
                .into(),
        };
        let equal = EqualTypes {
            classes: vec![class],
        };
        let ty = Type::Tuple(vec![parameter, text_tag(40_000)]);
        MENTION_SCANS.set(0);
        let mut projections = equal.projections([&ty]);
        assert_eq!(MENTION_SCANS.get(), 0);
        assert!(projections.next().is_some());
        let first = MENTION_SCANS.get();
        assert!(first > 0);
        assert_eq!(projections.count(), 3);
        assert!(MENTION_SCANS.get() > first);
    }

    /// GEN-7d, GEN-10: check storage directly with chains short enough
    /// to fail the assertion safely even without the bound (#4989).
    #[test]
    fn nested_readings_bound_expression_nodes_and_text_bytes() {
        let file = SourceMap::new().add("m.hgl", "x".repeat(22)).unwrap();
        let locations: Vec<_> = (0..22)
            .map(|i| Location::new(file, Span::new(i, i + 1)))
            .collect();
        let argument = |value| {
            Argument::Constant(Constant {
                text: String::new(),
                value,
            })
        };
        let name = |at| ConstantValue::Parameter {
            name: "x".to_string(),
            at,
        };
        for (start, count) in [
            (name(locations[21]), 15),
            (ConstantValue::Str("x".into()), 21),
        ] {
            let mut shapes = vec![Some(argument(start))];
            for &at in &locations[..count] {
                let twice = ConstantValue::Binary(
                    BinaryOperator::Add,
                    Box::new(name(at)),
                    Box::new(name(at)),
                );
                shapes.push(Some(argument(twice)));
            }
            resolve_nested_shapes(&locations[..=count], &mut shapes);
            assert!(shapes.iter().all(|shape| {
                shape
                    .as_ref()
                    .is_some_and(|given| stored_weight(given, &[]) <= WEIGHT)
            }));
            if count == 21 {
                assert_eq!(shapes[2], Some(argument(ConstantValue::Str("xxxx".into()))));
                assert!(matches!(
                    &shapes[11],
                    Some(Argument::Constant(Constant {
                        value: ConstantValue::Binary(..),
                        ..
                    }))
                ));
            }
        }
    }
}
