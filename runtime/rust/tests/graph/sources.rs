//! SOURCE-1 to SOURCE-4. A hand-written `for` over a list, a local `str`
//! across suspension and an early return, in a root graph and in a map.

use std::sync::Arc;

use hgl_engine::{
    Cx, Dict, Driver, FOREVER, Fault, In, Join, Late, Next, NodeDesc, Out, Phase, Piece, Place,
    Run, Source, Time, Wakes, Wiring, Yield, stored, types::Str,
};

use crate::common::START;
use crate::common::members::{
    Act::{Remove, Set},
    MAP, Random, Shown, cells, dict, said, say,
};

#[derive(Clone, Copy, Debug)]
enum Action {
    At(Time),
    After(Time),
    Return,
    BadPayload,
    BadWrite(Time),
}
use Action::{After, At, BadPayload, BadWrite, Return};

const SITE: Place = Place {
    file: "source.hgl",
    line: 7,
};

const WRITE_SITE: Place = Place { line: 12, ..SITE };

stored! {
    /// The local is also a payload. It cannot borrow the body or its inputs.
    struct List {
        index: i64,
        label: Str,
        source: Source<Str>,
    }
}

impl Piece for List {
    const DESC: &'static NodeDesc = &NodeDesc {
        name: "list",
        at: Place {
            file: "source.hgl",
            line: 1,
        },
    };
    const STOPS: bool = true;
    type Consts = Box<[Action]>;
    type Out = i64;
    source_hooks!(index: 0, label: Str::from(""));

    fn run(
        &mut self,
        list: &Self::Consts,
        (): (),
        out: &mut Out<'_, i64>,
        cx: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        self.source.resume(
            cx.now(),
            || {
                let Some(&action) = list.get(self.index as usize) else {
                    return Ok(None);
                };
                self.index += 1;
                // Read the suspended local before replacing it. The payload
                // carries the ordinal at evaluation, even if publication waits.
                if self.index > 1 {
                    assert_eq!(number(&self.label), self.index - 1);
                }
                self.label =
                    Str::from(format!("a long string across a yield {}", self.index).as_str());
                Ok(Some(match action {
                    At(t) => Yield::at(t, self.label.clone(), SITE),
                    After(d) => Yield::after(d, self.label.clone(), SITE),
                    Return => return Ok(None),
                    BadPayload => Yield::after(-1, payload()?, SITE),
                    BadWrite(d) => Yield::after(d, Str::from("-1"), WRITE_SITE),
                }))
            },
            |text, place| {
                // Stand in for a list delta writer checking a dynamic position (TYPE-16f).
                let index = number(&text);
                if index < 0 {
                    return Err(Fault::new("value.index_out_of_range", place));
                }
                out.write(index);
                Ok(())
            },
        )
    }

    fn stop(
        &mut self,
        _: &Self::Consts,
        (): (),
        out: In<'_, i64>,
        cx: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        say(format!(
            "{} {} {:?}",
            cx.now() - START,
            self.index,
            out.value()
        ));
        Ok(())
    }
}

fn number(text: &Str) -> i64 {
    text.as_str()
        .split_whitespace()
        .last()
        .unwrap()
        .parse()
        .unwrap()
}

fn payload() -> Result<Str, Fault> {
    Err(Fault::new(
        "numeric.division_by_zero",
        Place { line: 8, ..SITE },
    ))
}

fn graph(actions: &[Action]) -> Wiring {
    let mut wiring = Wiring::new();
    let wire = wiring.node::<List>(actions.into(), ());
    wiring.result(wire);
    wiring
}

/// SOURCE-1, SOURCE-4. The same plan may end before the body, during
/// suspension, after a bare return or after completion.
#[test]
fn stop_sees_the_body_and_restart_rebuilds_it() {
    let plan = Arc::new(graph(&[After(0), After(3), Return, After(1)]).plan());
    for (end, expected) in [
        (START, "0 0 None"),
        (START + 2, "0 2 Some(1)"),
        (FOREVER, "3 3 Some(2)"),
    ] {
        let mut run = Run::start(&plan, START, end).unwrap();
        while let Next::Cycle(now) = run.next(Driver::Simulation) {
            run.cycle(now).unwrap();
        }
        run.end().unwrap();
        assert_eq!(said(), [expected]);
    }
    assert_eq!(cells(graph(&[]), i64::change), (vec![], Ok(())));
    assert_eq!(said(), ["0 0 None"]);
}

/// SOURCE-3. Skip past targets, publish now, then wait. A walk without
/// delivery neither consumes a pending value nor re-enters a finished body.
#[test]
fn only_a_delivery_resumes_the_body() {
    let mut wiring = Wiring::new();
    let actions = [At(-1), At(0), At(START), After(3), Return, BadPayload];
    let wire = wiring.node::<List>(Box::new(actions), ());
    wiring.result(wire);
    let mut run = Run::start(&Arc::new(wiring.plan()), START, FOREVER).unwrap();
    for (offset, expected) in [(0, Some(3)), (1, None), (3, Some(4)), (4, None)] {
        let now = START + offset;
        if expected.is_none() {
            run.root_mut().wake(wire.node());
        } else {
            assert_eq!(run.next(Driver::Simulation), Next::Cycle(now));
        }
        run.cycle(now).unwrap();
        let value = run.root().result::<i64>().unwrap();
        assert_eq!(
            value.value().copied().filter(|_| value.modified()),
            expected
        );
    }
    assert_eq!(run.next(Driver::Simulation), Next::End);
    run.end().unwrap();
    assert_eq!(said(), ["4 5 Some(4)"]);
}

/// SOURCE-2, SOURCE-3, ERR-8. Validation follows payload evaluation. A
/// publication precedes the next step and stands when that step fails.
#[test]
fn failure_names_the_operation_and_keeps_the_publication() {
    for (actions, code, line, stopped) in [
        (vec![BadPayload], "numeric.division_by_zero", 8, "0 1 None"),
        (vec![After(-1)], "yield.negative_duration", 7, "0 1 None"),
        (vec![After(i64::MAX)], "numeric.out_of_range", 7, "0 1 None"),
        (
            vec![After(253_402_300_800_000_000 - START)],
            "numeric.out_of_range",
            7,
            "0 1 None",
        ),
        (
            vec![At(-5), At(-5)],
            "yield.non_increasing_time",
            7,
            "0 2 None",
        ),
        (
            vec![At(0), At(-1)],
            "yield.non_increasing_time",
            7,
            "0 2 None",
        ),
        (
            vec![After(0), At(START)],
            "yield.non_increasing_time",
            7,
            "0 2 Some(1)",
        ),
        (
            vec![After(2), After(0)],
            "yield.non_increasing_time",
            7,
            "2 2 Some(1)",
        ),
    ] {
        let error = cells(graph(&actions), i64::change).1.unwrap_err().first;
        assert_eq!((error.code, error.at), (code, Place { line, ..SITE }));
        assert_eq!((error.node, error.phase), (List::DESC, Phase::Run));
        assert_eq!(said(), [stopped]);
    }
}

/// TIME-7, TYPE-16f, ERR-5, ERR-17. Failure belongs to the yield that
/// supplied the change. Stop must see no step after the failed write.
#[test]
fn a_failed_write_stops_at_the_yield_even_after_suspension() {
    for delay in [0, 3] {
        let actions = [At(START - 1), BadWrite(delay), BadPayload];
        let (values, result) = cells(graph(&actions), i64::change);
        assert!(values.is_empty());
        let error = result.unwrap_err().first;
        assert_eq!(error.code, "value.index_out_of_range");
        assert_eq!((error.at, error.phase), (WRITE_SITE, Phase::Run));
        assert_eq!(said(), [format!("{delay} 2 None")]);
    }
}

/// TYPE-16f, ERR-17. A position is looked up before its change waits, and a failure of that is
/// one of the write: it is at the `yield`, whatever line the position stands on.
#[test]
fn a_late_change_fails_at_the_yield() {
    let looked_up = Fault::new("value.index_out_of_range", SITE);
    let fault = Late::<i64>::new(Err(looked_up))
        .take(WRITE_SITE)
        .unwrap_err();
    assert_eq!(
        (fault.code, fault.at),
        ("value.index_out_of_range", WRITE_SITE)
    );
    assert!(matches!(Late::new(Ok(7)).take(WRITE_SITE), Ok(7)));
}

/// SOURCE-3, MAP-7, CRUN-4. Re-entry starts a fresh body. The withdrawn
/// wake of the old member must not cause a cycle.
#[test]
fn removing_a_member_retires_its_suspended_source() {
    let mut wiring = Wiring::new();
    let keys = dict(
        &mut wiring,
        vec![
            (1, vec![Set(7, 1)]),
            (2, vec![Remove(7)]),
            (3, vec![Set(7, 2)]),
        ],
    );
    let mapped = wiring.map(MAP, Join::Inner, (keys,), |child, _| {
        child.node::<List>(Box::new([After(4)]), ())
    });
    wiring.result(mapped);
    let mut cycles = Vec::new();
    let mut values = Vec::new();
    crate::common::members::drive(
        wiring,
        |t| cycles.push(t),
        |t, input: In<'_, Dict<i64, i64>>| {
            if input.modified() {
                values.push((t, Dict::change(input)));
            }
        },
    )
    .unwrap();
    assert_eq!(cycles, [1, 2, 3, 7]);
    // MAP-10. Removing the last key publishes the empty dictionary.
    assert_eq!(values, [(2, "{}".to_owned()), (7, "{7: 1}".to_owned())]);
    assert_eq!(said(), ["2 1 None", "7 1 Some(1)"]);
}

#[derive(Debug, Default, PartialEq)]
struct Record {
    cells: Vec<(Time, i64)>,
    failure: Option<&'static str>,
}

/// SOURCE-2 to SOURCE-4. Lay out the whole trace in advance. A duration
/// counts from the last visible tick, or the start if there is none.
fn model(actions: &[Action]) -> Record {
    let mut record = Record::default();
    let mut targets = Vec::new();
    for (i, action) in actions.iter().enumerate() {
        let base = record.cells.last().map_or(START, |cell| cell.0);
        let target = match *action {
            At(t) => t,
            After(d) if d >= 0 => base + d,
            After(_) => {
                record.failure = Some("yield.negative_duration");
                break;
            }
            Return => break,
            BadPayload | BadWrite(_) => unreachable!(),
        };
        targets.push(target);
        if !targets.is_sorted_by(|one, two| one < two) {
            record.failure = Some("yield.non_increasing_time");
            break;
        }
        if target >= START {
            record.cells.push((target, i as i64 + 1));
        }
    }
    record
}

fn actual(actions: &[Action]) -> Record {
    let plan = Arc::new(graph(actions).plan());
    let mut run = Run::start(&plan, START, FOREVER).unwrap();
    let mut record = Record::default();
    while let Next::Cycle(now) = run.next(Driver::Simulation) {
        let done = run.cycle(now);
        let result = run.root().result::<i64>().unwrap();
        if result.modified() {
            record.cells.push((now, *result.value().unwrap()));
        }
        if let Err(error) = done {
            record.failure = Some(error.first.code);
            break;
        }
    }
    run.end().unwrap();
    assert_eq!(said().len(), 1);
    record
}

#[test]
fn random_yields_agree_with_the_model() {
    for seed in 0..if cfg!(miri) { 5 } else { 1000 } {
        let mut random = Random::new(seed);
        let mut actions = Vec::new();
        let mut time = START - random.below(12);
        for _ in 0..random.below(48) {
            let d = random.below(8) + 1;
            let action = match random.below(32) {
                0 => Return,
                1 => After(-1),
                2 => After(0),
                3 => At(time - random.below(3)),
                4..=16 => After(d),
                _ => At(time + d),
            };
            time = match action {
                At(t) => t,
                After(d) => time.max(START) + d,
                _ => time,
            };
            actions.push(action);
        }
        assert_eq!(actual(&actions), model(&actions), "{seed}: {actions:?}");
    }
}
