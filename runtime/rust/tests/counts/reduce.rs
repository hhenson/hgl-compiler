//! RED-3, RED-5. Count a reduction beside the same dictionary alone.
//! The step is fieldless, so the entire difference counts against the limit.

use std::sync::Arc;

use hgl_engine::{FOREVER, Run, Wiring};

use super::common::START;
use super::common::keyed::{Changes, one_key};
use super::common::reduce::Plus;
use super::{NOTHING, counted, walk};

#[derive(Clone, Copy, Debug)]
enum Form {
    Source,
    Tree,
    Ordered,
}

fn held(keys: i64, form: Form) -> i64 {
    let mut w = Wiring::new();
    let items = w.node::<Changes>(one_key(2, keys), ());
    match form {
        Form::Source => w.result(items),
        Form::Tree => {
            let sum = w.reduce::<Plus, _>(items, None);
            w.result(sum);
        }
        Form::Ordered => {
            let zero = w.replay(vec![(1, 0)]);
            let sum = w.reduce_ordered::<Plus>(items, zero);
            w.result(sum);
        }
    }
    let plan = Arc::new(w.plan());
    let (mut run, made) = counted(|| {
        let mut run = Run::start(&plan, START, FOREVER).unwrap();
        walk(&mut run, 1);
        run
    });
    assert_eq!(counted(|| walk(&mut run, 1)).1, NOTHING);
    assert_eq!(counted(|| run.cycle(START + 3).unwrap()).1, NOTHING);
    run.end().unwrap();
    made.bytes
}

#[test]
fn reduce_costs_at_most_sixteen_bytes_a_key_and_no_allocations_per_tick() {
    let sizes: &[i64] = if cfg!(miri) {
        &[32]
    } else {
        &[65_537, 100_000, 1_000_000]
    };
    for &keys in sizes {
        let source = held(keys, Form::Source);
        for form in [Form::Tree, Form::Ordered] {
            let extra = held(keys, form) - source;
            println!("{form:?} at {keys} keys: {extra} bytes");
            if !cfg!(miri) {
                assert!(extra > 0 && extra <= 16 * keys);
            }
        }
    }
}
