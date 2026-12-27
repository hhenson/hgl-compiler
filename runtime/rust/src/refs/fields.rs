//! CTRL-13, TIME-10. Delivery of selected entries in hand-wired graphs.
//! The resolver's output holds the reader's stamps. The former entry may
//! already have changed or left by the time the resolver runs.

use crate::memory::{In, Out, Stamped, Stored};
use crate::stored::registered;
use crate::{Cx, NEVER};

/// Values a resolver can deliver. Scalars are written whole. A record
/// carries a stamp per field, including when the field is another record.
pub trait Selected: Stored + Default {
    /// Deliver a publication or loss. On a change of endpoint every valid
    /// field publishes, even if the source has been quiet (CTRL-13).
    #[doc(hidden)]
    fn deliver(out: &mut Out<'_, Self>, source: Option<&Self>, sample: bool);
}

impl<T: Stored + Copy + Default> Selected for T {
    fn deliver(out: &mut Out<'_, Self>, source: Option<&Self>, _: bool) {
        match source {
            Some(value) => out.write(*value),
            None => out.invalidate(),
        }
    }
}

/// A small record of like-typed fields in a dictionary entry. For example,
/// a quote with independently valid bid and ask is a `Fields<i64, 2>`.
pub struct Fields<T, const N: usize> {
    parts: [Stamped<T>; N],
}

registered! {
    [T: Stored, const N: usize] Fields<T, N> { Self { parts } }
}

impl<T: Default, const N: usize> Default for Fields<T, N> {
    fn default() -> Self {
        Self {
            parts: std::array::from_fn(|_| Stamped::never(T::default())),
        }
    }
}

impl<T: Default, const N: usize> Fields<T, N> {
    /// Make an entry for a whole write in this evaluation. An omitted
    /// field has no value.
    pub fn new(cx: &Cx<'_>, values: [Option<T>; N]) -> Self {
        let mut fields = Self::default();
        for (part, value) in fields.parts.iter_mut().zip(values) {
            if let Some(value) = value {
                Out::new(part, cx.now()).write(value);
            }
        }
        fields
    }
}

impl<T: Selected, const N: usize> Selected for Fields<T, N> {
    fn deliver(out: &mut Out<'_, Self>, source: Option<&Self>, sample: bool) {
        let now = out.now();
        let sample = sample || !out.valid();
        for (index, part) in out.inside().parts.iter_mut().enumerate() {
            let next = source.map(|fields| &fields.parts[index]);
            let mut child = Out::new(part, now);
            match next.filter(|place| place.stamp() > NEVER) {
                Some(place) if sample || !child.valid() || place.stamp() == now => {
                    T::deliver(&mut child, Some(place.inside()), sample);
                }
                Some(_) => {}
                // Clear descendants on loss too. A later selection must not
                // remove anything that was lost in an earlier cycle.
                None if child.valid() => T::deliver(&mut child, None, false),
                None => {}
            }
        }
        if source.is_some() {
            out.publish();
        } else {
            out.invalidate();
        }
    }
}

impl<'c, T, const N: usize> In<'c, Fields<T, N>> {
    /// A field as seen by this reader, including its own stamp (CTRL-2).
    /// An absent record or out-of-range position gives an invalid input.
    pub fn field(self, index: usize) -> In<'c, T> {
        self.value()
            .and_then(|fields| fields.parts.get(index))
            .map_or_else(In::absent, |part| self.part(part))
    }

    /// Fields published this cycle, including all valid fields on a move.
    pub fn updated_fields(self) -> impl Iterator<Item = (usize, In<'c, T>)> {
        (0..N).filter_map(move |index| {
            let field = self.field(index);
            field.modified().then_some((index, field))
        })
    }

    /// CTRL-13. Only fields held before the cycle and absent now count.
    /// This also excludes a field first seen and lost on successive walks.
    pub fn removed_fields(self) -> impl Iterator<Item = usize> {
        (0..N).filter(move |&index| {
            let field = self.field(index);
            field.held_before() && !field.valid()
        })
    }
}

impl<T: Default, const N: usize> Out<'_, Fields<T, N>> {
    /// Publish one field of a member's result, retaining the other fields
    /// and their timestamps (TIME-7). A loss starts the next record empty.
    pub fn set_field(&mut self, index: usize, value: T) {
        let now = self.now();
        if !self.valid() {
            *self.inside() = Fields::default();
        }
        Out::new(&mut self.inside().parts[index], now).write(value);
        self.publish();
    }
}

/// Repeated walks and a reader starting in the cycle of a move.
#[cfg(test)]
mod tests {
    use super::*;

    type Quote = Fields<i64, 2>;

    /// CTRL-13, CTRL-2. The intermediate target has an ask, the last
    /// target has none. Only the first reader may have held it before.
    #[test]
    fn a_second_walk_uses_the_same_cycle_baseline() {
        let mut both = Quote::default();
        Out::new(&mut both.parts[0], 1).write(1);
        Out::new(&mut both.parts[1], 1).write(9);
        let mut bid = Quote::default();
        Out::new(&mut bid.parts[0], 1).write(2);

        for held in [false, true] {
            let mut place = Stamped::never(Quote::default());
            let initial = if held { &both } else { &bid };
            Quote::deliver(&mut Out::new(&mut place, 2), Some(initial), true);
            Quote::deliver(&mut Out::new(&mut place, 3), Some(&both), true);
            Quote::deliver(&mut Out::new(&mut place, 3), Some(&bid), true);

            let here = In::new(&place, 3);
            assert_eq!(here.removed_fields().next(), held.then_some(1));
            assert_eq!(here.updated_fields().count(), 1);
            assert_eq!(here.field(0).value(), Some(&2));
            let starting = In::outside(&place, 3, 3);
            assert_eq!(starting.removed_fields().count(), 0);
            assert_eq!(starting.updated_fields().count(), 1);
        }
    }
}
