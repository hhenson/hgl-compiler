//! Nodes that give or read a struct or a list of a fixed length, as generated
//! code writes them (TYPE-5). Their parts are `i64`s.

use hgl_engine::composite::{self, Both, Group, InPlace, Leaf, Row};
use hgl_engine::{Cx, Fault, In, NodeDesc, Out, Piece, stored};

use super::members::desc;

/// `struct Quote { bid: i64, ask: i64 }`
pub type Quote = Both<Leaf<i64>, Both<Leaf<i64>, ()>>;

/// A list, and then a struct of one field.
pub type Deep = Both<Row<Leaf<i64>, 3>, Both<Both<Leaf<i64>, ()>, ()>>;

/// The plain value of a [`Quote`].
pub fn quote(bid: i64, ask: i64) -> Both<i64, Both<i64, ()>> {
    let rest = Both {
        first: ask,
        rest: (),
    };
    Both { first: bid, rest }
}

fn read(input: In<'_, i64>) -> i64 {
    *input.value().expect("the node asked for its value")
}

node! {
    /// `when { return Quote(bid: x - 1, ask: x + 1) }`
    Split, 1, {}, (x: i64) -> InPlace<Quote>,
    |_own, out, _cx| {
        out.write(InPlace::of(quote(read(x) - 1, read(x) + 1)));
    }
}

node! {
    /// `when valid(ask, bid) { return ask - bid }`
    Spread, 2, {}, (ask: i64, bid: i64) -> i64,
    |_own, out, _cx| {
        if ask.valid() && bid.valid() {
            out.write(read(ask) - read(bid));
        }
    }
}

node! {
    /// `when all_valid(q) { return q.bid + q.ask }`
    Sum, 3, {}, (q: Group<Quote>) -> i64,
    |_own, out, _cx| {
        if composite::all_valid(&q) {
            out.write(read(q.first) + read(q.rest.first));
        }
    }
}

node! {
    /// `when { return [x, x * 2, x * 3] }`
    Ladder, 4, {}, (x: i64) -> InPlace<Row<Leaf<i64>, 3>>,
    |_own, out, _cx| {
        out.write(InPlace::of(Row([1, 2, 3].map(|by| read(x) * by))));
    }
}

node! {
    /// `when all_valid(xs) { var sum = 0; for x in xs { sum += x }; return sum }`
    Total, 5, {}, (xs: Group<Row<Leaf<i64>, 3>>) -> i64,
    |_own, out, _cx| {
        if composite::all_valid(&xs) {
            let mut sum = 0;
            for x in xs {
                sum += read(x);
            }
            out.write(sum);
        }
    }
}

node! {
    /// Parts at two depths.
    Nested, 6, {}, (x: i64) -> InPlace<Deep>,
    |_own, out, _cx| {
        let x = read(x);
        let inner = Both { first: x * 10, rest: () };
        let rest = Both { first: inner, rest: () };
        out.write(InPlace::of(Both { first: Row([x, x + 1, x + 2]), rest }));
    }
}

node! {
    /// A quote below 3, and no value from there on (END-4).
    Losing, 7, {}, (x: i64) -> InPlace<Quote>,
    |_own, out, _cx| {
        if read(x) < 3 {
            out.write(InPlace::of(quote(read(x), 0)));
        } else {
            out.invalidate();
        }
    }
}

node! {
    /// 1 where its input ticked, -1 where it lost its value, and else 0.
    Watch, 8, {}, (x: i64) -> i64,
    |_own, out, _cx| {
        out.write(i64::from(x.modified()) - i64::from(x.lost()));
    }
}

node! {
    /// TIME-7, END-11. The bid always ticks. The ask can hold or disappear.
    PartialQuote, 9, {}, (x: i64) -> InPlace<Quote>,
    |_own, out, cx| {
        use composite::Moved::{Given, Kept, Lost};
        let x = read(x);
        let mut edit = out.edit_parts::<2>(cx);
        let change = |first, ask| Both { first, rest: Both { first: ask, rest: () } };
        edit.publish(change(Given(x), Kept), Self::DESC.at)?;
        if x < 0 {
            edit.clear(change(Kept, Lost));
        } else if x % 2 == 0 {
            let bid = read(edit.parts().first);
            edit.publish(change(Kept, Given(bid + 1)), Self::DESC.at)?;
        }
    }
}

node! {
    /// What a quote published, in two digits and two: a part that it gave as its value, one
    /// that it lost as 7 and another as 0. -1 where it published nothing (END-3).
    Changed, 10, {}, (q: Group<Quote>) -> i64,
    |_own, out, _cx| {
        use composite::Moved::{Given, Kept, Lost};
        let digits = |part| match part {
            Given(value) => value,
            Lost => 7,
            Kept => 0,
        };
        out.write(composite::delta::<Quote>(&q).map_or(-1, |change| {
            digits(change.first) * 100 + digits(change.rest.first)
        }));
    }
}
