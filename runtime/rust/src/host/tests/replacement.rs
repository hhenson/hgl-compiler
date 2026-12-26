//! Whole dictionaries written as entries (TYPE-16). Only a unit test
//! can build the replacement through the engine's private Out::new.

use crate::common::members::Act::Set;
use crate::common::members::{
    Both, Hooked, INNER, OUTER, Pair, Shown, cells, desc, dict, gives, said, value,
};
use crate::common::refs::Sample;
use crate::memory::Stamped;
use crate::{Cx, Dict, Fault, In, Join, NodeDesc, Out, Piece, Wiring};

/// The node builds each book in a fresh place before moving it into the output.
type Books = Stamped<Dict<i64>>;

impl Piece for Books {
    const DESC: &'static NodeDesc = &desc("books", 1);
    type Consts = ();
    type In = (i64,);
    type Out = Dict<Dict<i64>>;

    fn init(_: &()) -> Result<Self, Fault> {
        Ok(Stamped::never(Dict::default()))
    }

    fn run(
        &mut self,
        _: &(),
        (key,): (In<'_, i64>,),
        out: &mut Out<'_, Self::Out>,
        cx: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        let input = *key.value().unwrap();
        let key = input.abs();
        if key != 0 {
            Out::new(self, cx.now()).set(key, key * 100);
        }
        out.set(10, std::mem::take(self.inside_mut()));
        if input < 0 {
            return Err(Fault::new("test.after_write", Self::DESC.at));
        }
        Ok(())
    }
}

/// MAP-7. A tick of the outer input must never reach the old member, even
/// when its slot is occupied by a different key.
fn split_replacement(key: i64, expected: &str) {
    let mut graph = Wiring::new();
    let tick = value(&mut graph, vec![(0, 1), (1, key)]);
    let books = graph.node::<Books>((), (tick,));
    let result = graph.map(OUTER, Join::Inner, (books,), |outer, (book,)| {
        let tick = outer.outer(tick);
        outer.map(INNER, Join::Inner, (book,), |inner, (x,)| {
            let tick = inner.outer(tick);
            inner.node::<Pair>((), (x, tick))
        })
    });
    graph.result(result);
    gives::<Dict<Dict<i64>>>(graph, &["0 {10: {1: 10001}}", expected]);
}

#[test]
fn an_empty_replacement_stops_the_old_member() {
    split_replacement(0, "1 {10: {} -1}");
}

#[test]
fn a_replacement_can_reuse_the_slot_for_another_key() {
    split_replacement(2, "1 {10: {2: 20002} -1}");
}

/// MAP-7, ERR-8. The writer failed after replacing the entry. The host
/// never gathered its new slots, but the stop hook still sees the loss.
#[test]
fn a_stop_before_gather_does_not_read_another_key() {
    let mut graph = Wiring::new();
    let tick = value(&mut graph, vec![(0, 1), (1, -2)]);
    let books = graph.node::<Books>((), (tick,));
    let result = graph.map(OUTER, Join::Inner, (books,), |outer, (book,)| {
        outer.map(INNER, Join::Inner, (book,), |inner, (x,)| {
            let key = inner.key();
            inner.node::<Hooked>((), (key, x, x))
        })
    });
    graph.result(result);
    said();
    let (_, ended) = cells(graph, Dict::<Dict<i64>>::change);
    let failure = ended.unwrap_err();
    assert_eq!(failure.first.code, "test.after_write");
    assert_eq!(failure.stop, None);
    assert_eq!(said(), ["start with 0", "stop 1 after 1 with None"]);
}

/// TIME-10, END-10. The selection and the saved entry both lose their
/// value. Only the selection sees the key in the next book.
#[test]
fn a_replacement_wakes_those_who_want_the_old_key() {
    let mut graph = Wiring::new();
    let tick = value(&mut graph, vec![(0, 1), (1, 0), (2, 1)]);
    let books = graph.node::<Books>((), (tick,));
    let who = dict(&mut graph, vec![(0, vec![Set(1, 1)])]);
    let result = graph.map(OUTER, Join::Inner, (books,), |outer, (book,)| {
        let who = outer.outer(who);
        outer.map(INNER, Join::Inner, (who,), |inner, (one,)| {
            let book = inner.outer_dict(book);
            let selected = inner.select(book, one);
            let saved = inner.node::<Sample>((), (one, selected));
            let saved = inner.follow(saved);
            inner.node::<Both>((), (selected, saved))
        })
    });
    graph.result(result);
    gives::<Dict<Dict<i64>>>(
        graph,
        &[
            "0 {10: {1: 20100}}",
            "1 {10: {1: 20000}}",
            "2 {10: {1: 40000}}",
        ],
    );
}
