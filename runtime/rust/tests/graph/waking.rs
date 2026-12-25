//! What wakes a node, and what does not.

use hgl_engine::{NodeId, Wiring};

use crate::nodes::{Act, Aside, Mixed, Pass, Play, Run};

/// A source, 1, read by a node, 2, whose value is the result.
fn passed() -> (Run, [NodeId; 1]) {
    let mut wiring = Wiring::new();
    let source = wiring.node::<Play>(1, ());
    let made = wiring.node::<Pass>(2, (source,));
    wiring.result(made);
    (Run::start(wiring.plan()), [source.node()])
}

/// TIME-3.
#[test]
fn a_write_wakes_a_reader() {
    let (mut run, source) = passed();
    assert_eq!(
        run.walk(10, &source, &[(1, Act::Write(3))]),
        ["run 2 3 new"]
    );
    assert_eq!(run.result(), Some((3, 10)));
    // Nothing is due, and nothing changes.
    assert_eq!(run.walk(20, &[], &[]), [""; 0]);
    assert_eq!(run.result(), Some((3, 10)));
}

/// TIME-9.
#[test]
fn an_equal_value_written_again_wakes_a_reader() {
    let (mut run, source) = passed();
    run.walk(10, &source, &[(1, Act::Write(3))]);
    assert_eq!(
        run.walk(20, &source, &[(1, Act::Write(3))]),
        ["run 2 3 new"]
    );
    assert_eq!(run.result(), Some((3, 20)));
}

/// END-4.
#[test]
fn a_loss_wakes_a_reader() {
    let (mut run, source) = passed();
    run.walk(10, &source, &[(1, Act::Write(3))]);
    assert_eq!(run.walk(20, &source, &[(1, Act::Lose)]), ["run 2 - lost"]);
    assert_eq!(run.result(), None);
}

/// END-5: nothing has happened to a value that was not there before. One that
/// was there is lost.
#[test]
fn a_write_taken_back_wakes_nobody() {
    let (mut run, source) = passed();
    assert_eq!(run.walk(10, &source, &[(1, Act::TakeBack)]), [""; 0]);
    assert_eq!(run.walk(20, &source, &[(1, Act::Lose)]), [""; 0]);
    run.walk(30, &source, &[(1, Act::Write(3))]);
    assert_eq!(
        run.walk(40, &source, &[(1, Act::TakeBack)]),
        ["run 2 - lost"]
    );
}

/// A source that is woken and writes nothing.
#[test]
fn an_evaluation_without_a_write_wakes_nobody() {
    let (mut run, source) = passed();
    run.walk(10, &source, &[(1, Act::Write(3))]);
    assert_eq!(run.walk(20, &source, &[]), ["run 1"]);
    // At the time of its last write too.
    run.walk(30, &source, &[(1, Act::Write(4))]);
    assert_eq!(run.walk(30, &source, &[]), ["run 1"]);
}

/// END-11.
#[test]
fn a_passive_input_wakes_nobody_and_its_latest_value_is_read() {
    let mut wiring = Wiring::new();
    let active = wiring.node::<Play>(1, ());
    let passive = wiring.node::<Play>(2, ());
    let made = wiring.node::<Aside>(3, (active, passive));
    wiring.result(made);
    let mut run = Run::start(wiring.plan());
    let (active, passive) = ([active.node()], [passive.node()]);
    for (now, value) in [(10, 7), (20, 8), (30, 9)] {
        assert_eq!(run.walk(now, &passive, &[(2, Act::Write(value))]), [""; 0]);
    }
    assert_eq!(
        run.walk(40, &active, &[(1, Act::Write(1))]),
        ["run 3 1 new 9"]
    );
    assert_eq!(run.result(), Some((10, 40)));
    assert_eq!(run.walk(50, &passive, &[(2, Act::Lose)]), [""; 0]);
    assert_eq!(
        run.walk(60, &active, &[(1, Act::Write(2))]),
        ["run 3 2 new -"]
    );
}

/// A list of connections is one input, with one bit for all of them.
#[test]
fn a_built_list_is_passive_as_one_input() {
    let mut wiring = Wiring::new();
    let [a, b, c, d] = [1, 2, 3, 4].map(|id| wiring.node::<Play>(id, ()));
    let made = wiring.node::<Mixed>(5, (a, [b, c], d));
    wiring.result(made);
    let mut run = Run::start(wiring.plan());
    let mut tick = |now, source: NodeId, id| {
        let said = run.walk(now, &[source], &[(id, Act::Write(id))]);
        said.first().cloned().unwrap_or_default()
    };
    assert_eq!(tick(10, b.node(), 2), "");
    assert_eq!(tick(20, c.node(), 3), "");
    assert_eq!(tick(30, d.node(), 4), "run 5 - 2 3 4 new");
    assert_eq!(tick(40, a.node(), 1), "run 5 1 new 2 3 4");
}
