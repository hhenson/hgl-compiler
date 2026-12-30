//! END-9. Keep the exit wake with the window, separate from the node
//! supplying its arrivals. FN-3 then removes the wake along with an unread
//! window, even when the supplier has other readers or a timer of its own.

use std::marker::PhantomData;

use super::{TimeWindow, Value};
use crate::stored::registered;
use crate::{Cx, Fault, In, NodeDesc, Out, Piece, Place, Stored, Time, Wakes, Wire, Wiring};

struct Timed<T, const MAX: Time, const MIN: Time> {
    exit: Wakes,
    of: PhantomData<fn(T) -> T>,
}

registered! {
    [T: Stored, const MAX: Time, const MIN: Time]
    Timed<T, MAX, MIN> { Self { exit, of } }
}

impl<T: Stored + Value, const MAX: Time, const MIN: Time> Piece for Timed<T, MAX, MIN> {
    const DESC: &'static NodeDesc = &NodeDesc {
        name: "rolling_window",
        at: Place {
            file: file!(),
            line: line!(),
        },
    };
    type Consts = ();
    type In = (T,);
    type Out = TimeWindow<T, MAX, MIN>;

    fn init((): &()) -> Result<Self, Fault> {
        Ok(Self {
            exit: Wakes::new(),
            of: PhantomData,
        })
    }

    fn wakes(&mut self) -> Option<&mut Wakes> {
        Some(&mut self.exit)
    }

    fn run(
        &mut self,
        (): &(),
        (input,): (In<'_, T>,),
        out: &mut Out<'_, Self::Out>,
        _: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        if input.lost() {
            self.exit.clear();
            out.clear_window();
        } else {
            // END-9. At an exit alone the input still holds its last value.
            let arrival = input.value().filter(|_| input.modified()).cloned();
            if (arrival.is_some() || self.exit.delivered())
                && let Some(next) = out.advance(arrival)
            {
                self.exit.at(next);
            }
        }
        Ok(())
    }
}

impl Wiring {
    /// TYPE-11, END-9. Each publication of `arrivals` adds one value.
    /// Withdrawal clears the window. A value leaves one microsecond past
    /// `MAX`, even if the supplier is silent. `MIN` is the required span.
    /// Two windows of the same bounds over one connection share a node (FN-3).
    pub fn time_window<T: Stored + Value, const MAX: Time, const MIN: Time>(
        &mut self,
        arrivals: Wire<T>,
    ) -> Wire<TimeWindow<T, MAX, MIN>> {
        self.written::<Timed<T, MAX, MIN>, _, _>((), (arrivals,), [arrivals.node()], [])
    }
}
