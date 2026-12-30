//! Graphs whose nodes give references (TIME-10, FN-16, END-10): the cases of
//! core's `reference_ticks.hgl` and those of hgl-compiler#3040. Random ones
//! are in `refs_model`. The key `"a"` is 1 here, and `"b"` is 2.
//!
//! A row of inputs or results is a text with a word for each cycle, from the one
//! at the start on: `_` where nothing happens, `null` where the value goes.
//!
//! The engine's own tests run them too, with walks that are left in the middle.

use hgl_engine::{
    Cx, Dict, Fault, In, Join, Keyed, Named, NodeDesc, Out, Piece, Place, Ref, Time, Wire, Wiring,
    stored,
};

use super::members::Act::{Clear, Remove, Set};
use super::members::{Act, INNER, MAP, Shown, Silent, dict, drive, gives, maybe};

/// A node of these programs.
pub const fn desc(name: &'static str, line: u32) -> NodeDesc {
    let file = "refs.hgl";
    let at = Place { file, line };
    NodeDesc { name, at }
}

// --- Nodes that give a reference ---

node! {
    /// `when modified(flag) { if flag { return high } return low }`
    Pick, 1, {},
    (flag: i64, low: Named<i64>, high: Named<i64>) -> Ref<i64>,
    |_own, out, _cx| {
        if flag.modified() {
            let high_one = flag.value().is_some_and(|flag| *flag != 0);
            out.name(if high_one { high.get() } else { low.get() });
        }
    }
}

node! {
    /// The same, when it is given another reference too.
    Follows, 7, {},
    (flag: i64, low: Named<i64>, high: Named<i64>) -> Ref<i64>,
    |_own, out, _cx| {
        let high_one = flag.value().is_some_and(|flag| *flag != 0);
        out.name(if high_one { high.get() } else { low.get() });
    }
}

node! {
    /// `when modified(target) { return target }`
    Relay, 2, {},
    (target: Named<i64>) -> Ref<i64>,
    |_own, out, _cx| {
        if target.modified() {
            out.name(target.get());
        }
    }
}

node! {
    /// `when modified(take) { return target }`
    Sample, 3, {},
    (take: i64, target: Named<i64>) -> Ref<i64>,
    |_own, out, _cx| {
        if take.modified() {
            out.name(target.get());
        }
    }
    const PASSIVE: u64 = 0b10;
}

/// FN-16. Both scalar and record entries follow the key as of the return.
macro_rules! entry_node {
    ($name:ident, $value:ty) => {
        node! {
            /// `when modified(key) { return d[key] }`
            $name, 4, {},
            (key: i64, d: Keyed<i64, $value>) -> Ref<$value>,
            |_own, out, _cx| {
                if let Some(at) = key.value() && key.modified() {
                    out.name(d.at(*at));
                }
            }
            const PASSIVE: u64 = 0b10;
        }
    };
}

entry_node!(Entry, i64);
entry_node!(QuoteAt, hgl_engine::Fields<i64, 2>);

node! {
    /// `when { return d[1] }`, which wakes for the whole dictionary.
    First, 5, {},
    (d: Keyed<i64, i64>) -> Ref<i64>,
    |_own, out, _cx| {
        if d.dict.valid() {
            out.name(d.at(1));
        }
    }
}

node! {
    /// 1 designates `a`, 2 clears the result, and 0 leaves it alone.
    Holds, 6, {},
    (sel: i64, a: Named<i64>) -> Ref<i64>,
    |_own, out, _cx| {
        match sel.value() {
            Some(1) if sel.modified() => out.name(a.get()),
            Some(2) if sel.modified() => out.invalidate(),
            _ => {}
        }
    }
}

node! {
    /// 1 designates `a` and 2 `b`, each after the other one.
    AwayAndBack, 8, { names: i64 = 0, since: Time = 0 },
    (sel: i64, a: Named<i64>, b: Named<i64>) -> Ref<i64>,
    |own, out, cx| {
        let sel = sel.value().copied().unwrap_or(0);
        let (before, last) = if sel == 1 { (b, a) } else { (a, b) };
        // Of the evaluations before, those count that changed what it names.
        assert_eq!(out.last_modified().unwrap_or(0), own.since);
        out.name(before.get());
        out.name(last.get());
        if own.names != sel {
            (own.names, own.since) = (sel, cx.now());
        }
    }
    const PASSIVE: u64 = 0b110;
}

node! {
    /// Whether it is above 0.
    Above, 9, {},
    (v: i64) -> bool,
    |_own, out, _cx| {
        if let Some(v) = v.value() {
            out.write(*v > 0);
        }
    }
}

node! {
    /// `return b`, with a parameter of another type that it never names.
    SecondOf, 10, {},
    (_a: Named<i64>, b: Named<bool>) -> Ref<bool>,
    |_own, out, _cx| {
        out.name(b.get());
    }
}

node! {
    /// The same, the other way round.
    SecondIn, 20, {},
    (_a: Named<bool>, b: Named<i64>) -> Ref<i64>,
    |_own, out, _cx| {
        out.name(b.get());
    }
}

// --- Nodes that read one ---

node! {
    /// `when { return item }`
    Item, 11, {},
    (item: i64) -> i64,
    |_own, out, _cx| {
        if let Some(item) = item.value() {
            out.write(*item);
        }
    }
}

node! {
    /// The value, -2 where it is not valid but modified, and else -1.
    Activity, 12, {},
    (input: i64) -> i64,
    |_own, out, _cx| {
        let without = if input.modified() { -2 } else { -1 };
        out.write(input.value().copied().unwrap_or(without));
    }
}

node! {
    /// `when modified(probe) { return valid(item) }`
    ItemValid, 13, {},
    (probe: i64, item: i64) -> i64,
    |_own, out, _cx| {
        if probe.modified() {
            out.write(item.valid().into());
        }
    }
}

node! {
    /// How often it woke.
    CountWakes, 14, { count: i64 = 0 },
    (_target: Named<i64>) -> i64,
    |own, out, _cx| {
        own.count += 1;
        out.write(own.count);
    }
}

node! {
    /// How often it woke, and as the last digit whether it holds a reference.
    CountRef, 15, { count: i64 = 0 },
    (target: Named<i64>) -> i64,
    |own, out, _cx| {
        own.count += 1;
        out.write(own.count * 10 + i64::from(target.valid()));
    }
}

node! {
    /// `when valid([]) { return modified(value) }`
    Watch, 16, {},
    (value: Named<i64>) -> i64,
    |_own, out, _cx| {
        out.write(value.modified().into());
    }
}

node! {
    /// `when modified(sel) { return valid(value) }`
    RefValid, 17, {},
    (sel: i64, value: Named<i64>) -> i64,
    |_own, out, _cx| {
        if sel.modified() {
            out.write(value.valid().into());
        }
    }
}

node! {
    /// `when modified(sel) { return modified(value) }`
    RefModified, 18, {},
    (sel: i64, value: Named<i64>) -> i64,
    |_own, out, _cx| {
        if sel.modified() {
            out.write(value.modified().into());
        }
    }
}

node! {
    /// The value, and in front how often it woke: it follows the value and the
    /// reference.
    Mixed, 19, { count: i64 = 0 },
    (value: i64, target: Named<i64>) -> i64,
    |own, out, _cx| {
        own.count += 1;
        assert!(target.valid());
        out.write(own.count * 100 + value.value().copied().unwrap_or(0));
    }
}

// --- Rows ---

/// The words of a row, each with its cycle.
pub fn words(row: &str) -> impl Iterator<Item = (Time, &str)> {
    (0..).zip(row.split_whitespace())
}

/// A source with one row of values.
pub fn row(wiring: &mut Wiring, row: &str) -> Wire<i64> {
    let cells = words(row).filter(|(_, word)| *word != "_");
    let cells = cells.map(|(time, word)| (time, word.parse().ok()));
    maybe(wiring, cells.collect())
}

/// A source with one row of acts on a dictionary.
pub fn keyed(wiring: &mut Wiring, acts: &[&[Act]]) -> Wire<Dict<i64, i64>> {
    let acts = (0..).zip(acts).filter(|(_, acts)| !acts.is_empty());
    dict(
        wiring,
        acts.map(|(time, acts)| (time, acts.to_vec())).collect(),
    )
}

/// Runs a graph, and compares the row of its result.
#[track_caller]
pub fn shows(expected: &str, wire: impl FnOnce(&mut Wiring) -> Wire<i64>) {
    let mut wiring = Wiring::new();
    let result = wire(&mut wiring);
    wiring.result(result);
    let mut cells = vec!["_".to_owned(); words(expected).count()];
    let ended = drive(
        wiring,
        |_| {},
        |time, result: In<'_, i64>| {
            if result.modified() || result.lost() {
                cells[time as usize] = i64::whole(result);
            }
        },
    );
    assert_eq!(ended, Ok(()));
    assert_eq!(cells.join(" "), expected);
}

/// The follower of `Item` or its like, after a node that gives a reference.
fn read<P>(wiring: &mut Wiring, reference: Wire<Ref<i64>>) -> Wire<i64>
where
    P: Piece<Consts = (), In = (i64,), Out = i64>,
{
    let followed = wiring.follow(reference);
    wiring.node::<P>((), (followed,))
}

/// `pick(flag, low, high)`, followed.
fn picked(wiring: &mut Wiring, [flag, low, high]: [&str; 3]) -> Wire<i64> {
    let [flag, low, high] = [flag, low, high].map(|cells| row(wiring, cells));
    let picked = wiring.node::<Pick>((), (flag, low, high));
    wiring.follow(picked)
}

/// Keeps an endpoint: `sample(take, target)`, followed.
fn sampled(wiring: &mut Wiring, take: &str, target: Wire<i64>) -> Wire<i64> {
    let take = row(wiring, take);
    let sampled = wiring.node::<Sample>((), (take, target));
    wiring.follow(sampled)
}

/// All cases, by name.
pub const CASES: [(&str, fn()); 17] = [
    ("picks", picks),
    ("relays", relays),
    ("selections", selections),
    ("ref followers", ref_followers),
    ("expiry", expiry),
    ("no reference", no_reference),
    ("programs of hgraph", programs),
    ("told", told),
    ("all", all),
    ("all saved", all_saved),
    ("a slot used again", a_slot_used_again),
    ("moves in the cycle of an end", moves_in_the_cycle_of_an_end),
    ("two results", two_results),
    ("one endpoint twice", one_endpoint_twice),
    ("a pick of a pick", a_pick_of_a_pick),
    ("a key without a value", a_key_without_a_value),
    ("away and back", away_and_back),
];

/// Core: `a_reader_is_undisturbed_by_a_designation_given_again`,
/// `a_reader_waits_for_a_target_that_has_not_published`,
/// `selector_moves_to_invalid`, and rows 1 and 8 of `references.md`.
fn picks() {
    shows("2 3 _ 1 4 _", |wiring| {
        let inputs = ["1 1 1 0 _ _", "1 _ _ _ 4 _", "2 3 _ _ _ 5"];
        let picked = picked(wiring, inputs);
        wiring.node::<Item>((), (picked,))
    });
    shows("1 _ 7 _ 1", |wiring| {
        let picked = picked(wiring, ["0 1 _ _ 0", "1 _ _ _ _", "_ _ 7 _ _"]);
        wiring.node::<Item>((), (picked,))
    });
    for (inputs, expected) in [
        (["0 1 _ _", "7 _ _ _", "_ _ _ 9"], "7 -1 _ 9"),
        // It never has a value, and what the other gives is not seen.
        (["1 _ 0", "1 2 3", "_ _ _"], "_ _ 3"),
        (["0 1 _", "1 2 3", "_ _ _"], "1 -1 _"),
        // The value goes where it is, and at a move.
        (["0 _ 1 0", "1 null _ 4", "_ 5 _ _"], "1 -1 5 4"),
    ] {
        shows(expected, |wiring| {
            let picked = picked(wiring, inputs);
            wiring.node::<Activity>((), (picked,))
        });
    }
    // `a_reader_is_not_valid_while_its_target_holds_no_value`
    shows("1 0 1 1 1", |wiring| {
        let picked = picked(wiring, ["0 1 _ _ 0", "1 _ _ _ _", "_ _ 7 _ _"]);
        let probe = row(wiring, "1 1 1 1 1");
        wiring.node::<ItemValid>((), (probe, picked))
    });
}

/// Core: `a_relay_subscribed_to_its_ref_parameter_follows_it` and
/// `a_relay_samples_its_ref_parameter_when_it_runs`.
fn relays() {
    shows("1 10 11", |wiring| {
        let picked = picked(wiring, ["0 1 _", "1 2 3", "10 10 11"]);
        let relayed = wiring.node::<Relay>((), (picked,));
        read::<Item>(wiring, relayed)
    });
    shows("1 2 3 11 12", |wiring| {
        let inputs = ["0 1 _ _ _", "1 2 3 4 5", "10 10 11 _ 12"];
        let picked = picked(wiring, inputs);
        let sampled = sampled(wiring, "1 _ _ 1 _", picked);
        wiring.node::<Item>((), (sampled,))
    });
}

/// `d[key]` in a graph, or as a node gives it.
fn selected(wiring: &mut Wiring, by_node: bool, key: &str, d: &[&[Act]]) -> Wire<i64> {
    let (key, d) = (row(wiring, key), keyed(wiring, d));
    if by_node {
        let entry = wiring.node::<Entry>((), (key, d));
        wiring.follow(entry)
    } else {
        wiring.select(d, key)
    }
}

/// Core: `a_designated_key_follows_later_membership`,
/// `switching_keys_follows_the_new_child`,
/// `a_live_key_selection_is_valid_only_while_its_entry_exists`,
/// `a_key_change_alone_does_not_change_the_selected_endpoint`,
/// `dictionary_key_moves_to_invalid` and
/// `losing_the_key_wakes_a_reader_of_a_quiet_price`.
fn selections() {
    for by_node in [false, true] {
        shows("_ 1 2 _ 5 31 35 _", |wiring| {
            let d: [&[Act]; 8] = [
                &[Clear],
                &[Set(1, 1)],
                &[Set(1, 2), Set(2, 30)],
                &[Remove(1), Set(2, 31)],
                &[Set(1, 5), Set(2, 31)],
                &[],
                &[Remove(1), Set(2, 35)],
                &[],
            ];
            let selected = selected(wiring, by_node, "1 _ _ _ _ 2 _ 2", &d);
            wiring.node::<Item>((), (selected,))
        });
        shows("7 _ 20 _ 21", |wiring| {
            let d: [&[Act]; 5] = [
                &[Set(1, 7)],
                &[Set(2, 20)],
                &[],
                &[Set(1, 8)],
                &[Set(2, 21)],
            ];
            let selected = selected(wiring, by_node, "1 _ 2 _ _", &d);
            wiring.node::<Item>((), (selected,))
        });
        let d: [&[Act]; 9] = [
            &[Set(1, 7)],
            &[],
            &[Set(2, 20)],
            &[Set(1, 8)],
            &[],
            &[],
            &[Remove(1)],
            &[Set(2, 21)],
            &[Set(1, 9)],
        ];
        let key = "_ 2 _ _ 1 1 _ _ _";
        shows("_ _ 20 _ 8 _ _ _ 9", |wiring| {
            let selected = selected(wiring, by_node, key, &d);
            wiring.node::<Item>((), (selected,))
        });
        shows("0 0 1 1 1 1 0 0 1", |wiring| {
            let selected = selected(wiring, by_node, key, &d);
            let probe = row(wiring, "1 1 1 1 1 1 1 1 1");
            wiring.node::<ItemValid>((), (probe, selected))
        });
        shows("7 -1 _ 9", |wiring| {
            let d: [&[Act]; 4] = [&[Set(1, 7)], &[], &[], &[Set(1, 7), Set(2, 9)]];
            let selected = selected(wiring, by_node, "1 2 _ _", &d);
            wiring.node::<Activity>((), (selected,))
        });
    }
    // A fixed key, by a node that wakes for each change of the dictionary.
    shows("_ 4 _ 7", |wiring| {
        let d: [&[Act]; 4] = [
            &[Clear],
            &[Set(1, 4)],
            &[Remove(1), Set(2, 8)],
            &[Set(1, 7), Remove(2)],
        ];
        let d = keyed(wiring, &d);
        let first = wiring.node::<First>((), (d,));
        read::<Item>(wiring, first)
    });
    // `key` is not what the node wakes for: it wakes again at 3.
    shows("1 _ 2 8", |wiring| {
        let d = keyed(wiring, &[&[Set(1, 1), Set(2, 8)], &[], &[Set(1, 2)], &[]]);
        let key = row(wiring, "1 _ _ 2");
        let entry = wiring.node::<Entry>((), (key, d));
        read::<Item>(wiring, entry)
    });
    // The key is itself a selection. It goes, and the price is quiet.
    shows("7 -1 _ 7", |wiring| {
        let prices = keyed(wiring, &[&[Set(3, 7)]]);
        let routes = keyed(wiring, &[&[Set(1, 3)], &[Clear], &[], &[Set(1, 3)]]);
        let one = row(wiring, "1");
        let route = wiring.select(routes, one);
        let price = wiring.select(prices, route);
        wiring.node::<Activity>((), (price,))
    });
}

/// Core: `a_ref_parameter_does_not_wake_its_node_for_its_target` and
/// `a_repeat_of_a_live_designation_does_not_wake_a_ref_follower`. Of hgraph:
/// `late`, whose target has no value when the graph starts, and which wakes then
/// all the same.
fn ref_followers() {
    for (target, expected) in [("1 2 3", "1 _ _"), ("_ _ 7 8", "1 _ _ _")] {
        shows(expected, |wiring| {
            let target = row(wiring, target);
            wiring.node::<CountWakes>((), (target,))
        });
    }
    shows("1 _ _", |wiring| {
        let target = row(wiring, "1 _ 2");
        let held = sampled(wiring, "1 2 3", target);
        wiring.node::<Watch>((), (held,))
    });
}

/// Core: `first_write_after_expiry_wakes_a_ref_follower_once` and
/// `an_ordinary_reader_gets_no_tick_after_expiry`.
fn expiry() {
    let d: [&[Act]; 4] = [&[Set(1, 1)], &[Remove(1)], &[], &[]];
    let held = |wiring: &mut Wiring| {
        let selected = selected(wiring, false, "1 _ _ _", &d);
        sampled(wiring, "1 _ 2 3", selected)
    };
    shows("1 _ 1 _", |wiring| {
        let held = held(wiring);
        wiring.node::<Watch>((), (held,))
    });
    shows("1 _ _ _", |wiring| {
        let held = held(wiring);
        wiring.node::<Item>((), (held,))
    });
    // END-4: it wakes once in the cycle of the end, and not again.
    shows("1 -1 _ _", |wiring| {
        let held = held(wiring);
        wiring.node::<Activity>((), (held,))
    });
    // What passes it on after the end names nothing, and says so once.
    shows("1 1 0 _", |wiring| {
        let held = held(wiring);
        let again = sampled(wiring, "1 1 1 _", held);
        let probe = row(wiring, "1 1 1 _");
        wiring.node::<RefModified>((), (probe, again))
    });
}

/// Core: a result that is not written, cleared, or empty: the cases from
/// `an_unwritten_or_cleared_result_holds_no_reference` to
/// `an_ordinary_reader_is_invalid_for_absent_and_empty_references`.
fn no_reference() {
    /// `sel`, what `Holds` gives for it, and that held once more.
    fn sources(wiring: &mut Wiring, sel: &str, again: bool) -> (Wire<i64>, Wire<i64>) {
        let (sel, a) = (row(wiring, sel), row(wiring, "1"));
        let holds = wiring.node::<Holds>((), (sel, a));
        let mut held = wiring.follow(holds);
        if again {
            let sample = wiring.node::<Sample>((), (sel, held));
            held = wiring.follow(sample);
        }
        (sel, held)
    }
    const SEL: &str = "0 1 2 1 0";
    for (again, valid, modified) in [
        (false, "0 1 0 1 1", "0 1 0 1 0"),
        // The empty designation is a reference, and a change.
        (true, "1 1 1 1 1", "1 1 1 1 0"),
    ] {
        shows(valid, |wiring| {
            let read = sources(wiring, SEL, again);
            wiring.node::<RefValid>((), read)
        });
        shows(modified, |wiring| {
            let read = sources(wiring, SEL, again);
            wiring.node::<RefModified>((), read)
        });
        shows("0 1 0 1 1", |wiring| {
            let read = sources(wiring, SEL, again);
            wiring.node::<ItemValid>((), read)
        });
    }
    shows("1 0 _ 1 _", |wiring| {
        let (_, held) = sources(wiring, "1 2 2 1 0", false);
        wiring.node::<Watch>((), (held,))
    });
    // `repeating_the_empty_designation_is_quiet`
    shows("1 0 0", |wiring| {
        let (_, held) = sources(wiring, "0 0 0", false);
        let again = sampled(wiring, "1 2 3", held);
        let poke = row(wiring, "1 2 3");
        wiring.node::<RefModified>((), (poke, again))
    });
}

/// hgraph's `saved` and `saved_absent`. In `saved` the entry goes in the fourth
/// cycle, where its reader wakes: hgraph's record did not show that before
/// hgl-compiler#2968.
fn programs() {
    let d: [&[Act]; 7] = [
        &[Clear],
        &[Set(1, 1)],
        &[Set(1, 2)],
        &[Remove(1)],
        &[Set(1, 5)],
        &[Set(1, 6)],
        &[Set(1, 7)],
    ];
    for by_node in [false, true] {
        for (take, d, expected) in [
            ("_ 1 _ _ _ 1 _", &d[..], "_ 1 2 -1 _ 6 7"),
            ("1 _ _", &d[..3], "_ _ _"),
        ] {
            shows(expected, |wiring| {
                let selected = selected(wiring, by_node, "1", d);
                let sampled = sampled(wiring, take, selected);
                wiring.node::<Activity>((), (sampled,))
            });
        }
    }
}

/// hgraph's `told` and `told_relay`: when a follower of the reference wakes.
fn told() {
    let d: [&[Act]; 6] = [
        &[Clear],
        &[Set(1, 1)],
        &[Set(1, 2)],
        &[Remove(1)],
        &[Set(1, 5)],
        &[Remove(1), Set(2, 6)],
    ];
    for relay in [false, true] {
        shows("11 21 _ 31 _ 41", |wiring| {
            let mut selected = selected(wiring, false, "1 _ _ _ 2 _", &d);
            if relay {
                let relayed = wiring.node::<Relay>((), (selected,));
                selected = wiring.follow(relayed);
            }
            wiring.node::<CountRef>((), (selected,))
        });
    }
}

/// `d` of `all` and `all_saved`.
const ALL: [&[Act]; 6] = [
    &[Set(1, 1)],
    &[Remove(1), Set(2, 2)],
    &[Set(1, 3), Remove(2)],
    &[Remove(1)],
    &[Set(1, 5)],
    &[Remove(1), Set(2, 6)],
];

/// hgraph's `all`: a member selects by its key, and more of them come and go.
fn all() {
    let who: [&[Act]; 5] = [
        &[Set(1, 1), Set(2, 2)],
        &[],
        &[],
        &[Remove(1), Remove(2), Set(3, 1)],
        &[Set(1, 2), Remove(3)],
    ];
    // With the node that tells -1, and with the selection itself as the result.
    for (activity, expected) in [
        (
            true,
            [
                "0 {1: 1}",
                "1 {1: -1, 2: 2}",
                "2 {1: 3, 2: -1}",
                // Key 3 has no value, so the result has none.
                "3 lost {} -1 -2",
                "5 {1: 6}",
            ],
        ),
        (
            false,
            [
                "0 {1: 1}",
                "1 {2: 2} -1",
                "2 {1: 3} -2",
                "3 lost {} -1",
                "5 {1: 6}",
            ],
        ),
    ] {
        let mut wiring = Wiring::new();
        let (d, who) = (keyed(&mut wiring, &ALL), keyed(&mut wiring, &who));
        let made = wiring.map(MAP, Join::Inner, (who,), |inner, (k,)| {
            let d = inner.outer_dict(d);
            let selected = inner.select(d, k);
            if activity {
                inner.node::<Activity>((), (selected,))
            } else {
                selected
            }
        });
        wiring.result(made);
        gives::<Dict<i64, i64>>(wiring, &expected);
    }
}

/// hgraph's `all_saved`: a member keeps the entry that it selected. At 2 the entry
/// of key 2 goes, as in [`programs`].
fn all_saved() {
    for by_node in [false, true] {
        let mut wiring = Wiring::new();
        let d = keyed(&mut wiring, &ALL);
        let who = keyed(&mut wiring, &[&[Set(1, 1), Set(2, 2)]]);
        let take = row(&mut wiring, "_ 1 _ _ _ 1");
        let made = wiring.map(MAP, Join::Inner, (who,), |inner, (k,)| {
            let (d, take) = (inner.outer_dict(d), inner.outer(take));
            let selected = if by_node {
                let entry = inner.node::<Entry>((), (k, d));
                inner.follow(entry)
            } else {
                inner.select(d, k)
            };
            let sampled = inner.node::<Sample>((), (take, selected));
            read::<Activity>(inner, sampled)
        });
        wiring.result(made);
        gives::<Dict<i64, i64>>(wiring, &["1 {2: 2}", "2 {2: -1}", "5 {2: 6}"]);
    }
}

/// Runs `d[key]`, and that kept from the first cycle on, as each reader sees it.
#[track_caller]
fn keeps(key: &str, d: &[&[Act]], selected_as: &str, kept_as: &str) {
    shows(selected_as, |wiring| {
        let selected = selected(wiring, false, key, d);
        wiring.node::<Activity>((), (selected,))
    });
    shows(kept_as, |wiring| {
        let selected = selected(wiring, false, key, d);
        let kept = sampled(wiring, "1", selected);
        wiring.node::<Activity>((), (kept,))
    });
}

/// Row 11 of `references.md`: what was kept never meets a later entry, whether
/// another key or the same one has the slot.
fn a_slot_used_again() {
    let other: [&[Act]; 4] = [
        &[Set(1, 1)],
        &[Remove(1)],
        &[Set(9, 9)],
        &[Set(9, 10), Set(1, 3)],
    ];
    keeps("1", &other, "1 -1 _ 3", "1 -1 _ _");
    let same: [&[Act]; 4] = [&[Set(1, 1)], &[Remove(1)], &[Set(1, 3)], &[Set(1, 4)]];
    keeps("1", &same, "1 -1 3 4", "1 -1 _ _");
    // END-5: removed and set again in one evaluation, it never left.
    let again: [&[Act]; 3] = [&[Set(1, 1)], &[Remove(1), Set(1, 4)], &[Set(1, 5)]];
    keeps("1", &again, "1 4 5", "1 4 5");
}

/// Row 12: it moves away as the old entry goes, and it moves to one that goes in
/// that cycle, or comes in it.
fn moves_in_the_cycle_of_an_end() {
    let both: &[Act] = &[Set(1, 1), Set(2, 2)];
    keeps("1 2", &[both, &[Remove(1)]], "1 2", "1 -1");
    keeps("1 2", &[both, &[Remove(2)]], "1 -1", "1 _");
    keeps("1 2", &[both, &[Remove(1), Remove(2)]], "1 -1", "1 -1");
    let comes: [&[Act]; 2] = [&[Set(1, 1)], &[Remove(1), Set(2, 2)]];
    keeps("1 2", &comes, "1 2", "1 -1");
    // The key goes, and no entry does.
    keeps(
        "1 null _ 1",
        &[&[Set(1, 1)], &[], &[Set(1, 3)], &[]],
        "1 -1 _ 3",
        "1 _ 3 _",
    );
}

/// A resolver wakes the readers of the value and those of the reference apart,
/// and a node that reads both once.
fn two_results() {
    let inputs = ["0 _ 1 1 _ 0", "1 2 _ _ _ _", "5 _ _ 6 7 _"];
    let counts = |wiring: &mut Wiring| {
        let picked = picked(wiring, inputs);
        let counts = wiring.node::<CountWakes>((), (picked,));
        let mixed = wiring.node::<Mixed>((), (picked, picked));
        let item = wiring.node::<Item>((), (picked,));
        (counts, mixed, item)
    };
    shows("1 _ 2 _ _ 3", |wiring| counts(wiring).0);
    shows("101 202 305 406 507 602", |wiring| counts(wiring).1);
    shows("1 2 5 6 7 2", |wiring| counts(wiring).2);
}

/// FN-16. A forwarded designation keeps its endpoint when the candidate
/// numbers change.
fn a_pick_of_a_pick() {
    shows("9 2 3 8 5", |wiring| {
        let inner = picked(wiring, ["0 1 0 _ 1", "1 _ 3 _ _", "2 _ _ _ 5"]);
        let (flag, x) = (row(wiring, "0 1 _ 0 1"), row(wiring, "9 _ _ 8 _"));
        // The first reference parameter is `x`, but its candidate follows both
        // of `inner` in wiring order. Each input maps to its own numbers.
        let outer = wiring.node::<Follows>((), (flag, x, inner));
        let relayed = wiring.follow(outer);
        let relayed = wiring.node::<Relay>((), (relayed,));
        read::<Item>(wiring, relayed)
    });
}

/// A key that comes without a value is a child all the same, and is named (MAP-10,
/// TIME-10). So a follower of the reference hears that it comes and goes.
fn a_key_without_a_value() {
    let entries = |wiring: &mut Wiring| {
        let a = keyed(
            wiring,
            &[&[Clear], &[Set(1, 5)], &[Set(1, 20)], &[Remove(1)]],
        );
        // It gives nothing up to 10.
        wiring.map(INNER, Join::Inner, (a,), |inner, (v,)| {
            inner.node::<Silent>((), (v,))
        })
    };
    shows("11 21 _ 31", |wiring| {
        let (d, one) = (entries(wiring), row(wiring, "1"));
        let selected = wiring.select(d, one);
        wiring.node::<CountRef>((), (selected,))
    });
    shows("_ _ 20 -1", |wiring| {
        let (d, one) = (entries(wiring), row(wiring, "1"));
        let selected = wiring.select(d, one);
        wiring.node::<Activity>((), (selected,))
    });
    let mut wiring = Wiring::new();
    let (d, who) = (entries(&mut wiring), keyed(&mut wiring, &[&[Set(7, 1)]]));
    let made = wiring.map(MAP, Join::Inner, (who,), |inner, (k,)| {
        let d = inner.outer_dict(d);
        let selected = inner.select(d, k);
        inner.node::<CountRef>((), (selected,))
    });
    wiring.result(made);
    gives::<Dict<i64, i64>>(wiring, &["0 {7: 11}", "1 {7: 21}", "3 {7: 31}"]);
}

/// What counts is what a node names at the end of its evaluation: to name another
/// endpoint in between is no change (END-5, TIME-7).
fn away_and_back() {
    shows("10 _ 20 _ 11", |wiring| {
        let inputs = ["1 1 2 2 1", "10 _ _ 11 _", "20 _ _ _ _"];
        let [sel, a, b] = inputs.map(|cells| row(wiring, cells));
        let named = wiring.node::<AwayAndBack>((), (sel, a, b));
        read::<Item>(wiring, named)
    });
}

/// Two parameters that are given the same connection name one endpoint. From one
/// to the other nothing changes (TIME-10).
fn one_endpoint_twice() {
    let picked = |wiring: &mut Wiring| {
        let (flag, x) = (row(wiring, "0 1 0 _"), row(wiring, "5 _ 6 7"));
        let picked = wiring.node::<Pick>((), (flag, x, x));
        wiring.follow(picked)
    };
    shows("5 _ 6 7", |wiring| {
        let picked = picked(wiring);
        wiring.node::<Item>((), (picked,))
    });
    shows("1 _ _ _", |wiring| {
        let picked = picked(wiring);
        wiring.node::<CountWakes>((), (picked,))
    });
}

node! {
    /// TIME-10, TIME-3. The activity filter must see the initial reference.
    FirstName, 60, { activity: hgl_engine::Activity = hgl_engine::Activity::new() },
    (r: Named<i64>) -> bool,
    |_own, out, _cx| {
        out.write(r.modified());
    }

    fn activity(&mut self) -> Option<&mut hgl_engine::Activity> {
        Some(&mut self.activity)
    }
}

node! {
    /// FN-16. Forward the last of twelve possible paths.
    Twelfth, 61, {},
    (_a: Named<i64>, _b: Named<i64>, _c: Named<i64>, _d: Named<i64>,
     _e: Named<i64>, _f: Named<i64>, _g: Named<i64>, _h: Named<i64>,
     _i: Named<i64>, _j: Named<i64>, _k: Named<i64>, last: Named<i64>) -> Ref<i64>,
    |_own, out, _cx| {
        out.name(last.get());
    }
}
