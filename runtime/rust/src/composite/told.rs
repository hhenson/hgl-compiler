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
use crate::collections::{Entries, Members, dict_literal, set_literal, sorted};
use crate::memory::Stored;
use crate::stored::registered;
use crate::types::{Member, Str, Value};

/// A value that a record can tell within another (`docs/architecture/runner.md`).
pub trait Told: Clone + PartialEq {
    /// Its text, with the names that its type does not have.
    fn told(&self, names: &Names) -> String;

    /// The texts of the members of a struct or a tuple, this one's and those after it.
    #[doc(hidden)]
    fn members(&self, _: &[(&'static str, Names)], _: &mut Vec<String>) {}

    /// Whether it is equal to `other`, where a set and a dictionary in either promise no
    /// order (OPS-2).
    #[doc(hidden)]
    fn same(&self, other: &Self, _: &Names) -> bool {
        self == other
    }

    /// The same of the members of a struct or a tuple.
    #[doc(hidden)]
    fn same_members(&self, _: &Self, _: &[(&'static str, Names)]) -> bool {
        true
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

    fn same(&self, other: &Self, names: &Names) -> bool {
        match (self, other) {
            (Some(one), Some(other)) => one.same(other, names),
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

    fn same(&self, other: &Self, names: &Names) -> bool {
        let [(_, key), (_, value)] = names.parts else {
            panic!("a dictionary names its key and its value");
        };
        self.0.same(&other.0, key) && self.1.same(&other.1, value)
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

    fn same(&self, other: &Self, names: &Names) -> bool {
        // Each member and each key is there once.
        let held = |of: &Names| {
            let mut parts = self.iter();
            parts.all(|part| other.iter().any(|held| part.same(held, of)))
        };
        self.len() == other.len()
            && match names.kind {
                Kind::Set => held(element(names)),
                Kind::Dict => held(names),
                _ => same_list(self, other, names),
            }
    }
}

impl<T: Told, const N: usize> Told for Row<T, N> {
    fn told(&self, names: &Names) -> String {
        list_text(&self.0, names)
    }

    fn same(&self, other: &Self, names: &Names) -> bool {
        same_list(&self.0, &other.0, names)
    }
}

fn same_list<T: Told>(one: &[T], other: &[T], names: &Names) -> bool {
    let mut pairs = one.iter().zip(other);
    pairs.all(|(one, other)| one.same(other, element(names)))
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

    fn same(&self, other: &Self, names: &Names) -> bool {
        self.same_members(other, names.parts)
    }

    fn same_members(&self, other: &Self, names: &[(&'static str, Names)]) -> bool {
        names.split_first().is_none_or(|((_, first), rest)| {
            self.first.same(&other.first, first) && self.rest.same_members(&other.rest, rest)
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

    /// Whether it is the value that the cell `expected` has. A set and a dictionary
    /// promise no order (OPS-2).
    pub fn meets(&self, expected: &Self) -> bool {
        self.value.same(&expected.value, D::NAMES)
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
        assert!(one.same(&other, &SET) && !one.same(&other, &LIST));
        assert!(!one.same(&vec![1, 3], &SET));
        let books = |first: &Vec<i64>, last: i64| vec![(last, vec![5]), (7, first.clone())];
        assert_eq!(books(&other, 8).told(&DICT), "{7: {1, 2}, 8: {5,}}");
        let turned = vec![(7, one.clone()), (8, vec![5])];
        assert!(books(&other, 8).same(&turned, &DICT));
        assert!(!books(&other, 9).same(&turned, &DICT));

        // TYPE-9. An ordinary atomic payload carries the indexed forms.
        let indexed = |entries: Vec<(i64, Vec<i64>)>| {
            entries
                .into_iter()
                .map(|(key, values)| (key, crate::collections::set(values)))
                .collect::<Entries<_, _>>()
        };
        let book = indexed(books(&other, 8));
        assert_eq!(book.told(&DICT), "{7: {1, 2}, 8: {5,}}");
        assert!(book.same(&indexed(turned), &DICT));
        assert!(!book.same(&indexed(books(&other, 9)), &DICT));
    }
}
