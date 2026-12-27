//! Replays a failing trace of a simulated world and reduces it to the
//! shortest one that fails at the same place (#3609, #3708).

/// Bounded scripts make an exact search feasible. Enumerate subsequences
/// by length, preserving their order. A greedy deletion can miss a shorter
/// reproducer when dropping any one of several events hides the fault.
pub fn shortest<T: Copy>(trace: &[T], mut fails: impl FnMut(&[T]) -> bool) -> Vec<T> {
    for len in 0..trace.len() {
        for mask in 0..1_u32 << trace.len() {
            if mask.count_ones() as usize != len {
                continue;
            }
            let candidate: Vec<_> = trace
                .iter()
                .enumerate()
                .filter_map(|(i, &event)| (mask & (1 << i) != 0).then_some(event))
                .collect();
            if fails(&candidate) {
                return candidate;
            }
        }
    }
    trace.to_vec()
}

#[derive(Default)]
struct Failure {
    site: Option<String>,
    report: String,
}

// catch_unwind returns the payload alone. Only the panic hook sees the
// file, line and column. The hook is shared by the test binary, so capture
// only inside a replay on this test's thread and forward other panics.
fn failure(run: impl FnOnce() + std::panic::UnwindSafe) -> Option<Failure> {
    thread_local! {
        static REPLAY: std::cell::Cell<Option<Failure>> = const { std::cell::Cell::new(None) };
    }
    static INSTALL: std::sync::Once = std::sync::Once::new();
    INSTALL.call_once(|| {
        let previous = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            if REPLAY.take().is_some() {
                REPLAY.set(Some(Failure {
                    site: info.location().map(ToString::to_string),
                    report: info.to_string(),
                }));
            } else {
                previous(info);
            }
        }));
    });
    let outer = REPLAY.replace(Some(Failure::default()));
    let result = std::panic::catch_unwind(run);
    let captured = REPLAY.replace(outer);
    result.err().and(captured)
}

/// Run one trace. Report a failure with the shortest trace that still fails
/// at the same assertion.
pub fn check<T: Copy + std::fmt::Debug + std::panic::RefUnwindSafe>(
    seed: u64,
    name: &str,
    trace: &[T],
    run: impl Fn(&[T]) + std::panic::RefUnwindSafe,
) {
    if let Some(mut fault) = failure(|| run(trace)) {
        let minimal = shortest(trace, |candidate| {
            if let Some(replay) = failure(|| run(candidate))
                && replay.site.is_some()
                && replay.site == fault.site
            {
                fault = replay;
                return true;
            }
            false
        });
        panic!(
            "{name} seed={seed}, shortest events={minimal:?}\n{}",
            fault.report
        );
    }
}

// Runs in every test binary that includes this module.
#[test]
fn reduction_preserves_the_assertion_site() {
    // #3609, review 14507. The first site can even produce the same
    // operands as the original failure. The second site needs two events.
    let panic = std::panic::catch_unwind(|| {
        check(42, "control", &[1, 2, 3], |events| {
            if events == [1] {
                assert_eq!(events[0] + 2, 0);
            }
            if events.starts_with(&[1, 2]) {
                assert_eq!(events.len(), 0);
            }
        });
    })
    .unwrap_err();
    let report = panic.downcast_ref::<String>().unwrap();
    assert!(
        report.contains("control seed=42, shortest events=[1, 2]"),
        "{report}"
    );
    assert!(report.contains("left: 2"), "{report}");
}
