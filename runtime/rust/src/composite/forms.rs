//! The two forms of a whole value that has a list of a fixed length in it (TYPE-10).
//!
//! The parts of an endpoint are in place, and there such a list is a [`Row`]. Value code
//! has it as it has any list, in a `Vec`. All else is the same in both:
//!
//! ```text
//! struct Book { top: i64, levels: list<i64, 2> }
//! of an endpoint      Both<i64, Both<Row<i64, 2>, ()>>
//! in value code       Both<i64, Both<Vec<i64>, ()>>
//! ```

use hgl_value_rules::compare::CmpResult;
use hgl_value_rules::temporal::{CivilDateTime, Date, DateTime, Duration, Time};

use super::{Both, Row};
use crate::types::{Member, Str};

/// A value in the form of an endpoint, whose form in value code is `O`.
pub trait Form<O> {
    /// The value as value code has it.
    fn ordinary(self) -> O;
    /// The value as an endpoint has it. Panics for a list of another length.
    fn engine(from: O) -> Self;
}

/// `value` as value code has it.
pub fn ordinary<E: Form<O>, O>(value: E) -> O {
    value.ordinary()
}

/// `value` as an endpoint has it.
pub fn engine<E: Form<O>, O>(value: O) -> E {
    E::engine(value)
}

macro_rules! alike {
    ($($ty:ty),*) => {$(
        impl Form<$ty> for $ty {
            fn ordinary(self) -> Self {
                self
            }

            fn engine(from: Self) -> Self {
                from
            }
        }
    )*};
}
alike!(
    (),
    bool,
    i64,
    f64,
    Str,
    Date,
    DateTime,
    CivilDateTime,
    Time,
    Duration,
    CmpResult,
    Member
);

impl<T: Form<U>, U> Form<Option<U>> for Option<T> {
    fn ordinary(self) -> Option<U> {
        self.map(T::ordinary)
    }

    fn engine(from: Option<U>) -> Self {
        from.map(T::engine)
    }
}

impl<A: Form<C>, B: Form<D>, C, D> Form<Both<C, D>> for Both<A, B> {
    fn ordinary(self) -> Both<C, D> {
        Both {
            first: self.first.ordinary(),
            rest: self.rest.ordinary(),
        }
    }

    fn engine(from: Both<C, D>) -> Self {
        Both {
            first: A::engine(from.first),
            rest: B::engine(from.rest),
        }
    }
}

impl<T: Form<U>, U, const N: usize> Form<Vec<U>> for Row<T, N> {
    fn ordinary(self) -> Vec<U> {
        self.0.into_iter().map(T::ordinary).collect()
    }

    fn engine(from: Vec<U>) -> Self {
        let parts: Vec<T> = from.into_iter().map(T::engine).collect();
        let parts = <[T; N]>::try_from(parts).ok();
        Row(parts.expect("a list of this length"))
    }
}

/// The entries of a dictionary, each with its key.
impl<K, V: Form<W>, W> Form<Vec<(K, W)>> for Vec<(K, V)> {
    fn ordinary(self) -> Vec<(K, W)> {
        let entries = self.into_iter();
        entries
            .map(|(key, value)| (key, value.ordinary()))
            .collect()
    }

    fn engine(from: Vec<(K, W)>) -> Self {
        let entries = from.into_iter();
        entries
            .map(|(key, value)| (key, V::engine(value)))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// TYPE-10: a list within a struct within a dictionary, there and back.
    #[test]
    fn a_list_changes_its_form_at_any_depth() {
        type Engine = Vec<(i64, Both<Option<i64>, Both<Row<i64, 2>, ()>>)>;
        type Ordinary = Vec<(i64, Both<Option<i64>, Both<Vec<i64>, ()>>)>;
        let both = |levels| Both {
            first: levels,
            rest: (),
        };
        let plain: Ordinary = vec![(
            7,
            Both {
                first: None,
                rest: both(vec![1, 2]),
            },
        )];
        let held: Engine = engine(plain.clone());
        assert_eq!(held[0].1.rest.first, Row([1, 2]));
        assert_eq!(ordinary::<Engine, Ordinary>(held), plain);
    }

    /// TYPE-10: a list of lists, and a comparison's outcome beside a list.
    #[test]
    fn nested_lists_and_outcomes_change_their_form() {
        type Outcome<L> = Both<CmpResult, Both<L, ()>>;
        let rows: Row<Row<i64, 2>, 2> = engine(vec![vec![1, 2], vec![3, 4]]);
        assert_eq!(rows, Row([Row([1, 2]), Row([3, 4])]));
        let of = |list| Both {
            first: CmpResult::Less,
            rest: Both {
                first: list,
                rest: (),
            },
        };
        let held: Outcome<Row<i64, 2>> = engine(of(vec![1, 2]));
        assert_eq!(held.rest.first, Row([1, 2]));
        assert_eq!(ordinary::<_, Outcome<Vec<i64>>>(held), of(vec![1, 2]));
    }
}
