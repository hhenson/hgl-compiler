//! The text of a value that has parts, and the record of an `atomic` one (TYPE-9).
//!
//! An `atomic` of a struct, a tuple or a list publishes one value, whose Rust type has
//! no names in it. So the text takes them from [`Names`], as that of the parts in place
//! does (`entries`):
//!
//! ```text
//! Both<i64, Both<Vec<i64>, ()>>   demo.book::Book(top: 3, levels: [1, 2])
//! ```

use std::marker::PhantomData;

use hgl_value_rules::temporal::{CivilDateTime, Date, DateTime, Duration, Time};

use super::entries::{element, struct_text, tuple_text};
use super::{Both, Described, Kind, Names, Row};
use crate::collections::{Entries, Members, close_pairs, dict_literal, entry, set_literal, sorted};
use crate::memory::Stored;
use crate::stored::registered;
use crate::tolerance::Tolerance;
use crate::types::{Member, Str, Value};

/// A value that a record can tell within another (`docs/architecture/runner.md`).
pub trait Told: Clone + PartialEq {
    /// Its text, with the names that its type does not have.
    fn told(&self, names: &Names) -> String;

    /// The texts of the members of a struct or a tuple, this one's and those after it.
    #[doc(hidden)]
    fn members(&self, _: &[(&'static str, Names)], _: &mut Vec<String>) {}

    /// Whether it is the `expected` value, each number `within` the tolerance (TST-4). A
    /// set and a dictionary in either promise no order (OPS-2).
    #[doc(hidden)]
    fn near(&self, expected: &Self, _: &Names, _: &mut Tolerance) -> bool {
        self == expected
    }

    /// The same of the members of a struct or a tuple.
    #[doc(hidden)]
    fn near_members(&self, _: &Self, _: &[(&'static str, Names)], _: &mut Tolerance) -> bool {
        true
    }

    /// The text of its key, of an entry of a dictionary.
    #[doc(hidden)]
    fn told_key(&self, _: &Names) -> String {
        String::new()
    }

    /// Whether the two are entries of a dictionary with one key, which is exact.
    #[doc(hidden)]
    fn same_key(&self, _: &Self, _: &Names) -> bool {
        false
    }
}

macro_rules! scalars {
    ($($ty:ty),*) => {$(
        impl Told for $ty {
            fn told(&self, _: &Names) -> String {
                let mut out = String::new();
                // FMT-5. A text inside another value has quotes.
                self.write_text(&mut out, true);
                out
            }

            fn near(&self, expected: &Self, _: &Names, within: &mut Tolerance) -> bool {
                Value::close(self, expected, within)
            }
        }
    )*};
}
scalars!(
    bool,
    i64,
    f64,
    Str,
    Date,
    DateTime,
    CivilDateTime,
    Time,
    Duration
);

/// TYPE-7. A member is written with its enum's name.
impl Told for Member {
    fn told(&self, _: &Names) -> String {
        self.text().to_owned()
    }
}

impl<T: Told> Told for Option<T> {
    fn told(&self, names: &Names) -> String {
        match self {
            Some(value) => value.told(names),
            None => "null".to_owned(),
        }
    }

    fn near(&self, expected: &Self, names: &Names, within: &mut Tolerance) -> bool {
        match (self, expected) {
            (Some(one), Some(other)) => one.near(other, names, within),
            (one, other) => one.is_none() && other.is_none(),
        }
    }
}

/// An entry of a dictionary, whose `names` are those of its key and its value.
impl<K: Told, V: Told> Told for (K, V) {
    fn told(&self, names: &Names) -> String {
        let [(_, key), (_, value)] = names.parts else {
            panic!("a dictionary names its key and its value");
        };
        format!("{}: {}", self.0.told(key), self.1.told(value))
    }

    fn near(&self, expected: &Self, names: &Names, within: &mut Tolerance) -> bool {
        let [_, (_, value)] = names.parts else {
            panic!("a dictionary names its key and its value");
        };
        self.same_key(expected, names) && self.1.near(&expected.1, value, within)
    }

    fn told_key(&self, names: &Names) -> String {
        let [(_, key), _] = names.parts else {
            panic!("a dictionary names its key and its value");
        };
        self.0.told(key)
    }

    fn same_key(&self, other: &Self, names: &Names) -> bool {
        let [(_, key), _] = names.parts else {
            panic!("a dictionary names its key and its value");
        };
        self.0.near(&other.0, key, &mut Tolerance::default())
    }
}

/// TYPE-9, EXPR-9. A set in an atomic record has sorted member text.
impl<K: Told + Eq + std::hash::Hash> Told for Members<K> {
    fn told(&self, names: &Names) -> String {
        let texts = self.iter().map(|member| member.told(element(names)));
        set_literal(&sorted(texts.collect()))
    }
}

/// TYPE-9, EXPR-9. A dictionary in an atomic record has sorted entry text.
impl<K: Told + Eq + std::hash::Hash, V: Told> Told for Entries<K, V> {
    fn told(&self, names: &Names) -> String {
        let texts = self.iter().map(|entry| entry.told(names));
        dict_literal(&sorted(texts.collect()))
    }

    fn near(&self, expected: &Self, names: &Names, within: &mut Tolerance) -> bool {
        let pairs = self.iter().map(|one| Some((one, entry(expected, &one.0)?)));
        let [_, (_, value)] = names.parts else {
            panic!("a dictionary names its key and its value");
        };
        self.len() == expected.len()
            && pairs.collect::<Option<Vec<_>>>().is_some_and(|pairs| {
                close_pairs(
                    pairs,
                    within,
                    |one| one.told_key(names),
                    |one, other, within| one.1.near(other, value, within),
                )
            })
    }
}

/// A list, a set or the entries of a dictionary, as the names say.
impl<T: Told> Told for Vec<T> {
    fn told(&self, names: &Names) -> String {
        let texts = |of: &Names| sorted(self.iter().map(|part| part.told(of)).collect());
        match names.kind {
            Kind::Set => set_literal(&texts(element(names))),
            Kind::Dict => dict_literal(&texts(names)),
            _ => list_text(self, names),
        }
    }

    fn near(&self, expected: &Self, names: &Names, within: &mut Tolerance) -> bool {
        self.len() == expected.len()
            && match names.kind {
                Kind::Set => same_set(self, expected, element(names)),
                Kind::Dict => near_entries(self, expected, names, within),
                _ => near_list(self, expected, names, within),
            }
    }
}

impl<T: Told, const N: usize> Told for Row<T, N> {
    fn told(&self, names: &Names) -> String {
        list_text(&self.0, names)
    }

    fn near(&self, expected: &Self, names: &Names, within: &mut Tolerance) -> bool {
        near_list(&self.0, &expected.0, names, within)
    }
}

fn near_list<T: Told>(seen: &[T], expected: &[T], names: &Names, within: &mut Tolerance) -> bool {
    let mut pairs = seen.iter().zip(expected);
    pairs.all(|(seen, expected)| seen.near(expected, element(names), within))
}

/// Of two sets of one length, whose members are exact (TST-4). Each is there once.
fn same_set<T: Told>(seen: &[T], expected: &[T], member: &Names) -> bool {
    let mut exact = Tolerance::default();
    let mut members = seen.iter();
    members.all(|one| {
        let mut others = expected.iter();
        others.any(|other| one.near(other, member, &mut exact))
    })
}

/// Of the entries of two dictionaries of one length. Each key is there once. Of the
/// values that are not near, the tolerance keeps the numbers of the first by the text of its
/// key, as it does for a dictionary that publishes its entries.
fn near_entries<T: Told>(
    seen: &[T],
    expected: &[T],
    names: &Names,
    within: &mut Tolerance,
) -> bool {
    let pairs = seen.iter().map(|one| {
        let mut others = expected.iter();
        Some((one, others.find(|other| one.same_key(other, names))?))
    });
    let Some(pairs) = pairs.collect::<Option<Vec<_>>>() else {
        return false;
    };
    close_pairs(
        pairs,
        within,
        |one| one.told_key(names),
        |one, other, within| one.near(other, names, within),
    )
}

fn list_text<T: Told>(elements: &[T], names: &Names) -> String {
    let texts = elements.iter().map(|part| part.told(element(names)));
    format!("[{}]", texts.collect::<Vec<_>>().join(", "))
}

/// The end of the parts.
impl Told for () {
    fn told(&self, _: &Names) -> String {
        String::new()
    }
}

impl<A: Told, B: Told> Told for Both<A, B> {
    fn told(&self, names: &Names) -> String {
        let mut texts = Vec::with_capacity(names.parts.len());
        self.members(names.parts, &mut texts);
        if names.kind == Kind::Struct {
            struct_text(names, texts)
        } else {
            tuple_text(&texts)
        }
    }

    fn members(&self, names: &[(&'static str, Names)], texts: &mut Vec<String>) {
        if let Some(((_, first), rest)) = names.split_first() {
            texts.push(self.first.told(first));
            self.rest.members(rest, texts);
        }
    }

    fn near(&self, expected: &Self, names: &Names, within: &mut Tolerance) -> bool {
        self.near_members(expected, names.parts, within)
    }

    fn near_members(
        &self,
        expected: &Self,
        names: &[(&'static str, Names)],
        within: &mut Tolerance,
    ) -> bool {
        names.split_first().is_none_or(|((_, first), rest)| {
            self.first.near(&expected.first, first, within)
                && self.rest.near_members(&expected.rest, rest, within)
        })
    }
}

/// TST-5, TST-16. A publication of an `atomic` composite, which is its value, told once.
/// `D` has the names.
pub struct AtomicRecord<V, D> {
    value: V,
    names: PhantomData<fn(D) -> D>,
}

registered! {
    [V: Stored, D: Described] AtomicRecord<V, D> { Self { value, names } }
}

// Deriving these would ask the same of the names.
impl<V: Clone, D> Clone for AtomicRecord<V, D> {
    fn clone(&self) -> Self {
        Self::new(self.value.clone())
    }
}

impl<V: Default, D> Default for AtomicRecord<V, D> {
    fn default() -> Self {
        Self::new(V::default())
    }
}

impl<V, D> AtomicRecord<V, D> {
    /// The record of `value`, and a cell that expects it.
    pub fn new(value: V) -> Self {
        Self {
            value,
            names: PhantomData,
        }
    }
}

impl<V: Told, D: Described> AtomicRecord<V, D> {
    /// The text of the value.
    pub fn to_text(&self) -> String {
        self.value.told(D::NAMES)
    }

    /// Whether it is the value that the cell `expected` has, each number `within` the
    /// tolerance (TST-4). A set and a dictionary promise no order (OPS-2).
    pub fn meets(&self, expected: &Self, within: &mut Tolerance) -> bool {
        self.value.near(&expected.value, D::NAMES, within)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// TYPE-7, TYPE-14, EXPR-8, EXPR-9: each kind of part has the text of the language.
    #[test]
    fn a_value_is_told_with_the_names_of_its_type() {
        const fn scalar(ty: &'static str) -> Names {
            Names {
                ty,
                kind: Kind::Scalar,
                parts: &[],
            }
        }
        const NAMES: Names = Names {
            ty: "m::Book",
            kind: Kind::Struct,
            parts: &[
                ("side", scalar("m::Side")),
                ("note", scalar("str?")),
                (
                    "levels",
                    Names {
                        ty: "list<tuple<i64>>",
                        kind: Kind::List,
                        parts: &[(
                            "",
                            Names {
                                ty: "tuple<i64>",
                                kind: Kind::Tuple,
                                parts: &[("", scalar("i64"))],
                            },
                        )],
                    },
                ),
            ],
        };
        let book = |note: Option<Str>| Both {
            first: Member::new(1, "Side.sell"),
            rest: Both {
                first: note,
                rest: Both {
                    first: vec![Both {
                        first: 3_i64,
                        rest: (),
                    }],
                    rest: (),
                },
            },
        };
        assert_eq!(
            book(Some("a".into())).told(&NAMES),
            "m::Book(side: Side.sell, note: \"a\", levels: [(3,)])"
        );
        assert_eq!(
            book(None).told(&NAMES),
            "m::Book(side: Side.sell, note: null, levels: [(3,)])"
        );
    }

    /// COLL-7, OPS-2, EXPR-9: a set and a dictionary have one text and are equal in any
    /// order, and a list is not.
    #[test]
    fn a_collection_within_a_value_has_no_order() {
        const NUMBER: Names = Names {
            ty: "i64",
            kind: Kind::Scalar,
            parts: &[],
        };
        const fn of(kind: Kind, parts: &'static [(&'static str, Names)]) -> Names {
            Names {
                ty: "",
                kind,
                parts,
            }
        }
        const SET: Names = of(Kind::Set, &[("", NUMBER)]);
        const DICT: Names = of(Kind::Dict, &[("", NUMBER), ("", SET)]);
        const LIST: Names = of(Kind::List, &[("", NUMBER)]);
        let (one, other) = (vec![1_i64, 2], vec![2_i64, 1]);
        assert_eq!(other.told(&SET), "{1, 2}");
        let mut exact = Tolerance::default();
        assert!(one.near(&other, &SET, &mut exact) && !one.near(&other, &LIST, &mut exact));
        assert!(!one.near(&vec![1, 3], &SET, &mut exact));
        let books = |first: &Vec<i64>, last: i64| vec![(last, vec![5]), (7, first.clone())];
        assert_eq!(books(&other, 8).told(&DICT), "{7: {1, 2}, 8: {5,}}");
        let turned = vec![(7, one.clone()), (8, vec![5])];
        assert!(books(&other, 8).near(&turned, &DICT, &mut exact));
        assert!(!books(&other, 9).near(&turned, &DICT, &mut exact));

        // TYPE-9. An ordinary atomic payload carries the indexed forms.
        let indexed = |entries: Vec<(i64, Vec<i64>)>| {
            entries
                .into_iter()
                .map(|(key, values)| (key, crate::collections::set(values)))
                .collect::<Entries<_, _>>()
        };
        let book = indexed(books(&other, 8));
        assert_eq!(book.told(&DICT), "{7: {1, 2}, 8: {5,}}");
        assert!(book.near(&indexed(turned), &DICT, &mut exact));
        assert!(!book.near(&indexed(books(&other, 9)), &DICT, &mut exact));
    }

    /// TST-4, NUM-4. The numbers of an `atomic` value are close at any depth. A member of a
    /// set and a key are exact.
    #[test]
    fn a_value_is_near_by_its_numbers() {
        const fn of(kind: Kind, parts: &'static [(&'static str, Names)]) -> Names {
            Names {
                ty: "",
                kind,
                parts,
            }
        }
        const NUMBER: Names = of(Kind::Scalar, &[]);
        const SET: Names = of(Kind::Set, &[("", NUMBER)]);
        const DICT: Names = of(Kind::Dict, &[("", NUMBER), ("", NUMBER)]);
        const BOOK: Names = of(Kind::Struct, &[("sizes", SET), ("prices", DICT)]);
        let book = |size: i64, prices: [(i64, f64); 2]| Both {
            first: vec![size],
            rest: Both {
                first: prices.to_vec(),
                rest: (),
            },
        };
        let seen = book(1, [(7, 1.0), (8, 2.0)]);
        let mut half = Tolerance::new(0.5, 0.0);
        assert!(seen.near(&book(1, [(8, 2.5), (7, 1.5)]), &BOOK, &mut half));
        assert!(!seen.near(
            &book(1, [(8, 2.5), (7, 1.5)]),
            &BOOK,
            &mut Tolerance::default()
        ));
        // The first key by its text, whichever entry comes first.
        assert!(!seen.near(&book(1, [(8, 3.0), (7, 4.0)]), &BOOK, &mut half));
        assert_eq!(half.take_apart(), Some(("1.0".into(), "4.0".into())));
        // A key that is the start of another comes before it.
        let seen_tens = book(1, [(10, 2.0), (1, 1.0)]);
        assert!(!seen_tens.near(&book(1, [(10, 3.0), (1, 4.0)]), &BOOK, &mut half));
        assert_eq!(half.take_apart(), Some(("1.0".into(), "4.0".into())));
        let mut wide = Tolerance::new(1.0, 0.0);
        for other in [book(2, [(7, 1.0), (8, 2.0)]), book(1, [(7, 1.0), (9, 2.0)])] {
            assert!(!seen.near(&other, &BOOK, &mut wide));
            assert_eq!(wide.take_apart(), None);
        }
        // An `atomic` payload of value code is indexed by its keys.
        let indexed = |prices: [(i64, f64); 2]| prices.into_iter().collect::<Entries<_, _>>();
        let prices = indexed([(10, 2.0), (1, 1.0)]);
        assert!(prices.near(&indexed([(1, 1.5), (10, 2.5)]), &DICT, &mut half));
        assert!(!prices.near(&indexed([(10, 3.0), (1, 4.0)]), &DICT, &mut half));
        assert_eq!(half.take_apart(), Some(("1.0".into(), "4.0".into())));
        assert!(!prices.near(&indexed([(10, 2.0), (2, 1.0)]), &DICT, &mut wide));
        assert_eq!(wide.take_apart(), None);
    }
}
