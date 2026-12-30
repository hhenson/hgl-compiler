//! Nodes that give or read a struct or a list of a fixed length, as generated
//! code writes them (TYPE-5). Their parts are `i64`s.

use hgl_engine::composite::{self, Both, Group, InPlace, Leaf, Row};
use hgl_engine::{Cx, Fault, In, NodeDesc, Out, Piece, Place, stored};

/// `struct Quote { bid: i64, ask: i64 }`
pub type Quote = Both<Leaf<i64>, Both<Leaf<i64>, ()>>;

/// The plain value of a [`Quote`].
pub fn quote(bid: i64, ask: i64) -> Both<i64, Both<i64, ()>> {
    let rest = Both {
        first: ask,
        rest: (),
    };
    Both { first: bid, rest }
}

/// Writes a node with no state. Its body names its inputs and its output.
macro_rules! node {
    ($(#[$doc:meta])* $name:ident, $input:ty => $output:ty, |$views:pat_param, $out:ident| $body:expr) => {
        stored! {
            $(#[$doc])*
            pub struct $name {}
        }
        impl Piece for $name {
            const DESC: &'static NodeDesc = &NodeDesc {
                name: stringify!($name),
                at: Place { file: "composites.hgl", line: line!() },
            };
            type Consts = ();
            type In = $input;
            type Out = $output;

            fn init(_: &()) -> Result<Self, Fault> {
                Ok($name {})
            }

            fn run(
                &mut self,
                _: &(),
                $views: <Self::In as hgl_engine::Inputs>::Views<'_>,
                $out: &mut Out<'_, Self::Out>,
                _: &mut Cx<'_>,
            ) -> Result<(), Fault> {
                $body;
                Ok(())
            }
        }
    };
}

fn read(input: In<'_, i64>) -> i64 {
    *input.value().expect("the node asked for its value")
}

node! {
    /// `when { return Quote(bid: x - 1, ask: x + 1) }`
    Split, (i64,) => InPlace<Quote>, |(x,), out| {
        out.write(InPlace::of(quote(read(x) - 1, read(x) + 1)))
    }
}

node! {
    /// `when valid(ask, bid) { return ask - bid }`
    Spread, (i64, i64) => i64, |(ask, bid), out| if ask.valid() && bid.valid() {
        out.write(read(ask) - read(bid))
    }
}

node! {
    /// `when all_valid(q) { return q.bid + q.ask }`
    Sum, (Group<Quote>,) => i64, |(q,), out| if composite::all_valid(&q) {
        out.write(read(q.first) + read(q.rest.first))
    }
}

node! {
    /// `when { return [x, x * 2, x * 3] }`
    Ladder, (i64,) => InPlace<Row<Leaf<i64>, 3>>, |(x,), out| {
        out.write(InPlace::of(Row([1, 2, 3].map(|by| read(x) * by))))
    }
}

node! {
    /// `when all_valid(xs) { var sum = 0; for x in xs { sum += x }; return sum }`
    Total, (Group<Row<Leaf<i64>, 3>>,) => i64, |(xs,), out| if composite::all_valid(&xs) {
        let mut sum = 0;
        for x in xs {
            sum += read(x);
        }
        out.write(sum)
    }
}

node! {
    /// A list and then a struct of one field, at two depths.
    Nested, (i64,) => InPlace<Both<Row<Leaf<i64>, 3>, Both<Both<Leaf<i64>, ()>, ()>>>, |(x,), out| {
        let x = read(x);
        let inner = Both { first: x * 10, rest: () };
        let rest = Both { first: inner, rest: () };
        out.write(InPlace::of(Both { first: Row([x, x + 1, x + 2]), rest }))
    }
}

node! {
    /// A quote below 3, and no value from there on (END-4).
    Losing, (i64,) => InPlace<Quote>, |(x,), out| if read(x) < 3 {
        out.write(InPlace::of(quote(read(x), 0)))
    } else {
        out.invalidate()
    }
}

node! {
    /// 1 where its input ticked, -1 where it lost its value, and else 0.
    Watch, (i64,) => i64, |(x,), out| {
        out.write(i64::from(x.modified()) - i64::from(x.lost()))
    }
}
