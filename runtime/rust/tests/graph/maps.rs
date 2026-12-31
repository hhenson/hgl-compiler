//! Graphs with a `map` (MAP-5 to MAP-12): the baseline programs, the small ones,
//! random ones against a model, and what the wiring makes of them.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;

use hgl_engine::{Cx, Dict, Fault, Join, NodeDesc, Out, Piece, Plan, Run, Wire, Wiring, stored};

use crate::common::keyed::{Load, checked, every_key, mapped, one_key};
use crate::common::members::Act::{Clear, Remove, Set};
use crate::common::members::{
    Both, Clears, Count, Finds, INNER, MAP, OUTER, SMALL, Sampled, Shown, Silent, cells, desc,
    dict, gives, maybe, random, random_nested, rows, said, value,
};
use crate::common::{Step, keyed};

/// Miri takes long, so there the runs are short and compared with nothing else
/// than themselves.
const TICKS: i64 = if cfg!(miri) { 5 } else { 1000 };

/// hgraph's last cells, of hgl `d36fa74f` with hgraph 0.9.41
/// (hgl-compiler#2929).
#[test]
fn the_baseline_programs_give_what_hgraph_gave() {
    let one: fn(i64) -> Load = |keys| one_key(TICKS, keys);
    let every: fn(i64) -> Load = |keys| every_key(TICKS, keys);
    for (load, keys, map, expected) in [
        (one, 100, false, 2_192_917),
        (every, 100, false, 208_450_007),
        (one, 1, true, 1_002_007),
        (one, 100, true, 2_200_605),
        (one, 5000, true, 477_522_514),
        (every, 100, true, 258_600_007),
    ] {
        let keys = if cfg!(miri) { keys.min(9) } else { keys };
        let (cells, ended) = cells(checked(load(keys), map), i64::change);
        assert_eq!(ended, Ok(()));
        if cfg!(miri) {
            assert_eq!(cells.len(), 1);
        } else {
            assert_eq!(cells, [format!("{TICKS} {expected}")], "of {keys} keys");
        }
    }
}

#[test]
fn mapped_out_gives_what_hgraph_gave() {
    let mut wiring = Wiring::new();
    let source = wiring.node::<keyed::Changes>(one_key(5, 3), ());
    let made = mapped(&mut wiring, source);
    wiring.result(made);
    gives::<Dict<i64, i64>>(
        wiring,
        &[
            "1 {0: 3, 1: 4, 2: 5}",
            "2 {1: 5}",
            "3 {0: 6}",
            "4 {2: 7}",
            "5 {1: 9}",
        ],
    );
}

#[test]
fn the_small_programs_give_their_cells() {
    crate::run_cases(&SMALL);
}

/// How many seeds, and how many cycles of each.
const RUNS: (u64, i64) = if cfg!(miri) { (2, 25) } else { (40, 2000) };

#[test]
fn random_members_agree_with_the_model() {
    (0..RUNS.0).for_each(|seed| random(seed, RUNS.1));
}

#[test]
fn random_members_of_members_agree_with_the_model() {
    (0..RUNS.0).for_each(|seed| random_nested(seed, RUNS.1));
}

node! {
    /// How often it ran.
    Ran, 40, { ran: i64 = 0 },
    (_dict: Dict<i64, i64>) -> i64,
    |own, out, _cx| {
        own.ran += 1;
        out.write(own.ran);
    }
}

/// MAP-10: a key without a value wakes a `map` over the dictionary, and no
/// other reader of it.
#[test]
fn a_key_without_a_value_wakes_only_a_map() {
    let script = vec![
        (1, vec![Set(1, 1)]),
        (2, vec![Set(2, 2)]),
        (3, vec![Remove(1)]),
        (4, vec![Set(2, 20)]),
    ];
    // The members of the second `map` start with the keys, and have a value of
    // their own from then on.
    let expected = ["1 {1: 1}", "2 {2: 2}", "3 {} -1", "4 {2: 22}"];
    for other_reader in [false, true] {
        let mut wiring = Wiring::new();
        let d = dict(&mut wiring, script.clone());
        let silent = wiring.map(MAP, Join::Inner, (d,), |inner, (v,)| {
            inner.node::<Silent>((), (v,))
        });
        let ran = wiring.node::<Ran>((), (silent,));
        let made = wiring.map(MAP, Join::Inner, (silent,), |inner, (v,)| {
            let key = inner.key();
            inner.node::<Told>((), (key, v))
        });
        if other_reader {
            let both = wiring.node::<Two>((), (ran, made));
            wiring.result(both);
            // It ran once, when the first entry got its value.
            gives::<i64>(wiring, &["1 0", "2 0", "3 0", "4 1"]);
        } else {
            wiring.result(made);
            gives::<Dict<i64, i64>>(wiring, &expected);
        }
    }
}

node! {
    /// The first, whenever the second changes.
    Two, 44, {},
    (ran: i64, _dict: Dict<i64, i64>) -> i64,
    |_own, out, _cx| {
        out.write(ran.value().copied().unwrap_or(0));
    }
}

/// The same of an entry that is a dictionary: its key comes without a value, and
/// a `map` over the entry in a member hears of it.
#[test]
fn a_key_without_a_value_in_an_entry_wakes_the_map_over_it() {
    let mut wiring = Wiring::new();
    // The digits of a row are all below 10, so none of them gets through.
    let numbers = vec![
        (1, vec![Set(7, 1)]),
        (2, vec![Set(7, 21)]),
        (3, vec![Set(7, 20)]),
    ];
    let numbers = dict(&mut wiring, numbers);
    let rows = rows(&mut wiring, numbers);
    let silent = wiring.map(OUTER, Join::Inner, (rows,), |inner, (row,)| {
        inner.map(INNER, Join::Inner, (row,), |inner, (v,)| {
            inner.node::<Silent>((), (v,))
        })
    });
    let made = wiring.map(OUTER, Join::Inner, (silent,), |inner, (row,)| {
        inner.map(INNER, Join::Inner, (row,), |inner, (v,)| {
            let key = inner.key();
            inner.node::<Told>((), (key, v))
        })
    });
    wiring.result(made);
    let expected = ["1 {7: {0: 0}}", "2 {7: {1: 1}}", "3 {7: {} -0}"];
    gives::<Dict<i64, Dict<i64, i64>>>(wiring, &expected);
}

node! {
    /// The key, and the value where there is one.
    Told, 41, {},
    (key: i64, v: i64) -> i64,
    |_own, out, _cx| {
        let [key, v] = [key, v].map(|input| input.value().copied().unwrap_or(0));
        out.write(key + v);
    }
}

/// An entry that never had a value leaves one of two dictionaries. Its member has
/// lost nothing and is not woken (END-5).
#[test]
fn an_entry_without_a_value_is_not_lost() {
    let mut wiring = Wiring::new();
    let script = vec![
        (1, vec![Set(1, 1), Set(2, 20)]),
        (2, vec![Remove(1)]),
        (3, vec![Remove(2)]),
    ];
    let a = dict(&mut wiring, script);
    let a = wiring.map(MAP, Join::Inner, (a,), |inner, (v,)| {
        inner.node::<Silent>((), (v,))
    });
    let b = dict(&mut wiring, vec![(1, vec![Set(1, 5), Set(2, 6)])]);
    let made = wiring.map(MAP, Join::Outer, (a, b), |inner, (a, b)| {
        inner.node::<Both>((), (a, b))
    });
    wiring.result(made);
    let expected = ["1 {1: 10005, 2: 12006}", "3 {2: 20006}"];
    gives::<Dict<i64, i64>>(wiring, &expected);
}

/// Whether an entry has a value when it leaves is what counts, not whether it had
/// one when it came (END-5).
#[test]
fn an_entry_may_gain_and_clear_its_value_before_it_leaves() {
    let mut wiring = Wiring::new();
    let script = vec![
        (1, vec![Set(1, 0), Set(2, 5)]),
        (2, vec![Set(1, 6), Set(2, 0)]),
        (3, vec![Remove(1), Remove(2)]),
    ];
    let a = dict(&mut wiring, script);
    let a = wiring.map(MAP, Join::Inner, (a,), |inner, (v,)| {
        inner.node::<Clears>((), (v,))
    });
    let b = dict(&mut wiring, vec![(1, vec![Set(1, 1), Set(2, 2)])]);
    let made = wiring.map(MAP, Join::Outer, (a, b), |inner, (a, b)| {
        inner.node::<Both>((), (a, b))
    });
    wiring.result(made);
    let expected = [
        "1 {1: 10001, 2: 10502}",
        "2 {1: 20601, 2: 20002}",
        "3 {1: 30001}",
    ];
    gives::<Dict<i64, i64>>(wiring, &expected);
}

/// A value from outside is cleared in the cycle in which a member starts. The one
/// that is new had none to lose. The other one is woken by the loss (END-4).
#[test]
fn a_member_that_starts_loses_nothing() {
    let mut wiring = Wiring::new();
    let d = vec![(1, vec![Set(1, 1)]), (2, vec![Set(2, 2)])];
    let d = dict(&mut wiring, d);
    let base = value(&mut wiring, vec![(1, 3), (2, 0)]);
    let base = wiring.node::<Clears>((), (base,));
    let made = wiring.map(MAP, Join::Inner, (d,), |inner, (v,)| {
        let (key, base) = (inner.key(), inner.outer(base));
        inner.node::<Finds>((), (key, v, v, base))
    });
    wiring.result(made);
    said();
    gives::<Dict<i64, i64>>(wiring, &["1 {1: 1}", "2 {1: 1, 2: 2}"]);
    let mut told = said();
    told.retain(|told| told.starts_with("run"));
    // No order of two members is promised.
    told[1..].sort_unstable();
    let expected = [
        "run 1: 1 0 ago new, 1 0 ago new, 3 0 ago new",
        "run 1: 1 1 ago, 1 1 ago, - lost",
        "run 2: 2 0 ago new, 2 0 ago new, -",
    ];
    assert_eq!(told, expected);
}

/// The key alone, or an entry that nothing reads.
#[test]
fn a_member_may_give_its_key() {
    let mut wiring = Wiring::new();
    let d = dict(
        &mut wiring,
        vec![(1, vec![Set(5, 1), Set(7, 1)]), (2, vec![Set(5, 2)])],
    );
    let made = wiring.map(MAP, Join::Inner, (d,), |inner, _| inner.key::<i64>());
    wiring.result(made);
    gives::<Dict<i64, i64>>(wiring, &["1 {5: 5, 7: 7}"]);
}

/// A dictionary that never had a value gives a `map` that has none. An empty
/// one gives an empty one.
#[test]
fn a_map_is_valid_with_its_dictionary() {
    for (script, expected) in [
        (vec![], &[][..]),
        (vec![(2, vec![Clear])], &["2 {}"]),
        (vec![(2, vec![Remove(1)])], &[]),
    ] {
        let mut wiring = Wiring::new();
        let d = dict(&mut wiring, script);
        let base = value(&mut wiring, vec![(1, 1), (3, 1)]);
        let made = wiring.map(MAP, Join::Inner, (d,), |inner, (v,)| {
            let base = inner.outer(base);
            inner.node::<Told>((), (base, v))
        });
        wiring.result(made);
        gives::<Dict<i64, i64>>(wiring, expected);
    }
}

/// TIME-3: what only passive inputs of the members read wakes none of them.
#[test]
fn a_passive_connection_from_outside_wakes_no_member() {
    let mut wiring = Wiring::new();
    let d = dict(
        &mut wiring,
        vec![(1, vec![Set(1, 1)]), (3, vec![Set(1, 2)])],
    );
    let base = value(&mut wiring, vec![(1, 10), (2, 20)]);
    let made = wiring.map(MAP, Join::Inner, (d,), |inner, (v,)| {
        let base = inner.outer(base);
        inner.node::<Sampled>((), (v, base))
    });
    wiring.result(made);
    gives::<Dict<i64, i64>>(wiring, &["1 {1: 11}", "3 {1: 22}"]);
}

/// A dictionary from outside, split by a `map` in a member.
#[test]
fn a_member_splits_a_dictionary_from_outside() {
    let mut wiring = Wiring::new();
    let d = dict(
        &mut wiring,
        vec![(1, vec![Set(1, 0)]), (3, vec![Set(2, 0)])],
    );
    let all = dict(
        &mut wiring,
        vec![(1, vec![Set(7, 1)]), (2, vec![Set(8, 2)])],
    );
    let made = wiring.map(MAP, Join::Inner, (d,), |inner, _| {
        let all = inner.outer(all);
        inner.map(MAP, Join::Inner, (all,), |inner, (v,)| {
            inner.node::<Count>((), (v,))
        })
    });
    wiring.result(made);
    let expected = [
        "1 {1: {7: 101}}",
        "2 {1: {8: 102}}",
        // To the new member all of it is new.
        "3 {2: {7: 101, 8: 102}}",
    ];
    gives::<Dict<i64, Dict<i64, i64>>>(wiring, &expected);
}

/// The message of the panic that `run` ends in.
fn panic_of<R>(run: impl FnOnce() -> R) -> String {
    let Err(panic) = catch_unwind(AssertUnwindSafe(run)) else {
        panic!("it did not panic")
    };
    match panic.downcast::<String>() {
        Ok(message) => *message,
        Err(panic) => (*panic.downcast::<&str>().expect("a message")).to_owned(),
    }
}

/// The plan of a source and a `map` over it, wired by `inner`.
fn plan_of(inner: impl FnOnce(&mut Wiring, Wire<i64>, Wire<i64>) -> Wire<i64>) -> Plan {
    let mut wiring = Wiring::new();
    let d = dict(&mut wiring, vec![]);
    let base = value(&mut wiring, vec![]);
    let made = wiring.map(MAP, Join::Inner, (d,), |graph, (v,)| inner(graph, base, v));
    wiring.result(made);
    wiring.plan()
}

/// TIME-2.3, FN-3: the host depends on an argument that no used node of a member reads
/// too, so its producer stays. The node of the member that reads it goes.
#[test]
fn an_argument_that_no_member_reads_keeps_its_producer() {
    let used = plan_of(|inner, base, v| {
        let base = inner.outer(base);
        inner.node::<Told>((), (base, v))
    });
    assert_eq!(used.nodes(), 3);
    let unused = plan_of(|inner, base, v| {
        let base = inner.outer(base);
        inner.node::<Step>(1, (base,));
        inner.node::<Step>(1, (v,))
    });
    assert_eq!(unused.nodes(), 3);
}

node! {
    /// Is there though nothing reads it.
    Sink, 43, {},
    (_v: i64) -> (),
    |_own, _out, _cx| {}
    const SINK: bool = true;
}

/// A `map` that nothing reads is left out, unless a node with no result is in
/// its members.
#[test]
fn a_sink_in_a_member_keeps_the_map() {
    for (sink, nodes) in [(false, 0), (true, 2)] {
        let mut wiring = Wiring::new();
        let d = dict(&mut wiring, vec![]);
        wiring.map(MAP, Join::Inner, (d,), |inner, (v,)| {
            if sink {
                inner.node::<Sink>((), (v,));
            }
            inner.node::<Step>(1, (v,))
        });
        assert_eq!(wiring.plan().nodes(), nodes);
    }
}

#[test]
fn a_wire_of_the_wrong_wiring_is_refused() {
    const OTHER: &str = "a wire of one wiring used in another";
    // A wire from outside needs `outer`.
    let direct = || plan_of(|inner, base, v| inner.node::<Told>((), (base, v)));
    assert_eq!(panic_of(direct), OTHER);
    // One from inside is no wire of the graph around.
    let own = || plan_of(|inner, _, v| inner.outer(v));
    assert_eq!(panic_of(own), OTHER);
    for port in [
        || plan_of(|_, _, v| v),
        || plan_of(|inner, base, _| inner.outer(base)),
    ] {
        assert_eq!(
            panic_of(port),
            "the result of a member is a node of its own graph"
        );
    }
    let around = || plan_of(|_, base, _| base);
    assert_eq!(panic_of(around), OTHER);
    // Also where it has the number of an entry inside.
    let first = || {
        let mut wiring = Wiring::new();
        let base = value(&mut wiring, vec![]);
        let d = dict(&mut wiring, vec![]);
        wiring.map(MAP, Join::Inner, (d,), |_, _| base)
    };
    assert_eq!(panic_of(first), OTHER);
    const NO_OUTER: &str = "this wiring is not the inside of a `map`";
    assert_eq!(panic_of(|| Wiring::new().key::<i64>()), NO_OUTER);
    let alone = || {
        let mut wiring = Wiring::new();
        let base = value(&mut wiring, vec![]);
        wiring.outer(base)
    };
    assert_eq!(panic_of(alone), NO_OUTER);
}

/// MAP-10: a member can give on its own entry or a value that all of them share, and
/// one that is a node of the member needs no copy. Its result follows the input, also
/// where that loses its value.
#[test]
fn a_member_gives_on_what_it_reads() {
    for shared in [false, true] {
        let mut wiring = Wiring::new();
        let entries = dict(
            &mut wiring,
            vec![
                (1, vec![Set(1, 5)]),
                (2, vec![Set(2, 6)]),
                (3, vec![Remove(2)]),
                (4, vec![Set(1, 7)]),
            ],
        );
        let base = maybe(&mut wiring, vec![(1, Some(8)), (5, None), (6, Some(9))]);
        let made = wiring.map(MAP, Join::Inner, (entries,), |inner, (own,)| {
            let base = inner.outer(base);
            let given = inner.owned(if shared { base } else { own });
            assert!(inner.owned(given).node() == given.node());
            given
        });
        wiring.result(made);
        let expected: &[&str] = if shared {
            &[
                "1 {1: 8}",
                "2 {2: 8}",
                "3 {} -2",
                "5 lost {} -1",
                "6 {1: 9}",
            ]
        } else {
            &["1 {1: 5}", "2 {2: 6}", "3 {} -2", "4 {1: 7}"]
        };
        gives::<Dict<i64, i64>>(wiring, expected);
    }
}

/// Two runs share the plan, and nothing else.
#[test]
fn a_plan_is_shared_by_two_runs() {
    let mut wiring = Wiring::new();
    let numbers = dict(
        &mut wiring,
        vec![(1, vec![Set(1, 21)]), (2, vec![Remove(1)])],
    );
    let made = rows(&mut wiring, numbers);
    wiring.result(made);
    let plan = Arc::new(wiring.plan());
    let mut runs = [10, 20].map(|now| Run::start(&plan, now, 100).expect("it starts"));
    let mut cycle = |nth: usize, now| {
        runs[nth].cycle(now).expect("no node fails");
        let result = runs[nth].root().result::<Dict<i64, Dict<i64, i64>>>();
        Dict::change(result.expect("a result"))
    };
    assert_eq!(cycle(0, 11), "{1: {0: 1, 1: 2}}");
    assert_eq!(cycle(0, 12), "{} -1");
    assert_eq!(cycle(1, 21), "{1: {0: 1, 1: 2}}");
    for mut run in runs {
        run.end().expect("it stops");
    }
}

node! {
    /// Counts notifications of the whole result (TIME-3).
    CountModified, 90, {},
    (rows: Dict<i64, Dict<i64, i64>>) -> (),
    |_own, _out, _cx| {
        assert!(rows.modified());
        crate::common::members::say(Dict::whole(rows));
    }
    const SINK: bool = true;
}

/// MAP-10, TIME-2, TIME-3. One row publishes a value. Either row gains a
/// key without a value at the same time. Only the splitter hears of it.
#[test]
fn a_second_walk_delivers_only_the_new_keys() {
    second_walk(1, "{1: {0: 0, 1: 1}, 2: {0: 0}}");
    second_walk(2, "{1: {0: 0}, 2: {0: 0, 1: 1}}");
}

fn second_walk(key: i64, expected: &str) {
    use crate::common::Alone;
    use crate::common::members::Row;
    use crate::common::refs::Item;

    let mut graph = Wiring::new();
    let a = dict(
        &mut graph,
        vec![(0, vec![Set(1, 1), Set(2, 1)]), (1, vec![Set(1, 5)])],
    );
    let b = dict(&mut graph, vec![(1, vec![Set(key, 10)])]);
    let rows = graph.map(OUTER, Join::Outer, (a, b), |outer, (a, b)| {
        // Each nonzero digit gives a key. Only digits of a give values.
        let [a, b] = [a, b].map(|v| outer.node::<Row>((), (v,)));
        outer.map(INNER, Join::Outer, (a, b), |inner, (digit, _)| {
            inner.node::<Item>((), (digit,))
        })
    });
    graph.node::<CountModified>((), (rows,));
    let keys = graph.map(MAP, Join::Inner, (rows,), |outer, (row,)| {
        outer.map(INNER, Join::Inner, (row,), |inner, _| inner.key::<i64>())
    });
    graph.result(keys);
    let mut run = Alone::start(&Arc::new(graph.plan()), 9).unwrap();
    run.wake(a.node());
    run.cycle(9).unwrap();
    said();
    run.wake(a.node());
    run.cycle(10).unwrap();
    assert_eq!(said(), ["{1: {0: 5}, 2: {0: 1}}"]);
    run.wake(b.node());
    run.cycle(10).unwrap();
    assert_eq!(
        Dict::<i64, Dict<i64, i64>>::whole(run.result().unwrap()),
        expected
    );
    assert!(said().is_empty());
    run.stop().unwrap();
}
