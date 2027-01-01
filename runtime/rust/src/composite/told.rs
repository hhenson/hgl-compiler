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
use crate::memory::{In, Out, Stored};
use crate::piece::{Cx, Fault, NodeDesc, Piece, Place};
use crate::stored::registered;
use crate::types::{Member, Str, Value};
use crate::wiring::{Wire, Wiring};

/// A value that a record can tell within another (`docs/architecture/runner.md`).
pub trait Told: Clone {
    /// Its text, with the names that its type does not have.
    fn told(&self, names: &Names) -> String;

    /// The texts of the members of a struct or a tuple, this one's and those after it.
    #[doc(hidden)]
    fn members(&self, _: &[(&'static str, Names)], _: &mut Vec<String>) {}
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
}

impl<T: Told> Told for Vec<T> {
    fn told(&self, names: &Names) -> String {
        list_text(self, names)
    }
}

impl<T: Told, const N: usize> Told for Row<T, N> {
    fn told(&self, names: &Names) -> String {
        list_text(&self.0, names)
    }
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

impl<V: PartialEq, D> PartialEq for AtomicRecord<V, D> {
    fn eq(&self, other: &Self) -> bool {
        self.value == other.value
    }
}

impl<V: Stored + Told + Default, D: Described> AtomicRecord<V, D> {
    /// The text of the value.
    pub fn to_text(&self) -> String {
        self.value.told(D::NAMES)
    }

    /// CEVAL-4. Observe the result through a node at recorder rank.
    pub fn record(wiring: &mut Wiring, wire: Wire<V>) {
        let result = wiring.node::<RecordAtomic<V, D>>((), (wire,));
        wiring.result(result);
    }
}

struct RecordAtomic<V, D>(PhantomData<crate::replay::Of<V, D>>);

registered! {
    [V: Stored, D: Described] RecordAtomic<V, D> { Self(marker) }
}

impl<V: Stored + Clone + Default, D: Described> Piece for RecordAtomic<V, D> {
    const DESC: &'static NodeDesc = &NodeDesc {
        name: "record",
        at: Place {
            file: file!(),
            line: line!(),
        },
    };
    type Consts = ();
    type In = (V,);
    type Out = AtomicRecord<V, D>;

    fn init(_: &()) -> Result<Self, Fault> {
        Ok(Self(PhantomData))
    }

    fn run(
        &mut self,
        _: &(),
        (whole,): (In<'_, V>,),
        out: &mut Out<'_, Self::Out>,
        _: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        if let Some(value) = whole.value().filter(|_| whole.modified()) {
            out.write(AtomicRecord::new(value.clone()));
        }
        Ok(())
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
}
