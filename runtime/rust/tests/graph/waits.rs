//! Nodes with a `scheduler` or an `alarm` (CAP-4, CAP-5, TIME-8, TIME-11).

use hgl_engine::{Phase, Wire, Wiring};

use crate::common::START;
use crate::common::waits::Ask::{After, Cancel};
use crate::common::waits::{Ask, CASES, asks, earliest};
use crate::common::waits_model::random_waits;
use crate::timed::simulate;

#[test]
fn the_cases_give_their_rows_in_their_cycles() {
    for (name, runs) in CASES {
        println!("{name}");
        runs();
    }
}

/// How many seeds each of four tests has, and how many times each has.
const RUNS: (u64, i64) = if cfg!(miri) { (1, 25) } else { (15, 2000) };

/// The seeds are shared by four tests, which run at the same time.
fn random(part: u64) {
    let (seeds, steps) = RUNS;
    for seed in part * seeds..(part + 1) * seeds {
        let had = random_waits(seed, steps);
        println!("seed {seed}: {had:?}");
        let enough = had.evaluations > 1000 && had.woken > 100 && had.left > 10 && had.dropped > 10;
        assert!(enough || cfg!(miri), "seed {seed}: {had:?}");
    }
}

#[test]
fn random_waits_agree_with_the_model_0() {
    random(0);
}

#[test]
fn random_waits_agree_with_the_model_1() {
    random(1);
}

#[test]
fn random_waits_agree_with_the_model_2() {
    random(2);
}

#[test]
fn random_waits_agree_with_the_model_3() {
    random(3);
}

/// Where a run fails, as `line: code`, and in which phase.
fn fails(wire: impl FnOnce(&mut Wiring) -> Wire<i64>) -> (String, Phase) {
    let mut wiring = Wiring::new();
    let made = wire(&mut wiring);
    wiring.result(made);
    let failed = simulate(wiring.plan()).failed.expect("it fails").first;
    (format!("{}: {}", failed.at.line, failed.code), failed.phase)
}

/// CAP-4: a duration is above 0, and in `start` it may be 0. The failure is at the
/// call, here the second of the script.
#[test]
fn a_duration_that_is_not_positive_fails_at_its_call() {
    let code = "2: schedule.non_positive_duration";
    let scripts: [&'static [Ask]; 3] = [
        &[After(3, None), After(0, None)],
        &[After(3, Some("a")), After(0, Some("a"))],
        &[After(3, None), After(-1, None)],
    ];
    for script in scripts {
        let failed = fails(|wiring| asks(wiring, script, false, "7"));
        assert_eq!(failed, (code.to_owned(), Phase::Run));
    }
    let script = &[After(0, None), After(-1, None)];
    let failed = fails(|wiring| asks(wiring, script, true, "7"));
    assert_eq!(failed, (code.to_owned(), Phase::Start));
    // An alarm: the node `earliest` is at line 4.
    for x in ["0", "-1"] {
        let failed = fails(|wiring| earliest(wiring, x));
        let code = "4: schedule.non_positive_duration".to_owned();
        assert_eq!(failed, (code, Phase::Run));
    }
}

/// CAP-4, TYPE-2: the time of a wake is a `datetime`, whose last one is that of the
/// year 9999.
#[test]
fn a_wake_after_the_last_time_is_out_of_range() {
    const LEFT: i64 = 253_402_300_799_999_999 - START;
    let ok: &[Ask] = &[After(LEFT, None), Cancel(None)];
    let mut wiring = Wiring::new();
    let made = asks(&mut wiring, ok, false, "7");
    wiring.result(made);
    assert!(simulate(wiring.plan()).failed.is_none());
    let scripts: [&'static [Ask]; 2] = [
        &[After(1, None), After(LEFT + 1, None)],
        &[After(1, None), After(i64::MAX, Some("a"))],
    ];
    for script in scripts {
        let failed = fails(|wiring| asks(wiring, script, false, "7"));
        assert_eq!(failed, ("2: numeric.out_of_range".to_owned(), Phase::Run));
    }
    let far = format!("{}", i64::MAX);
    let failed = fails(|wiring| earliest(wiring, &far));
    assert_eq!(failed, ("4: numeric.out_of_range".to_owned(), Phase::Run));
}
