//! Two enums of one name, each of its own module, as hgl-rust writes them, compiled with this
//! test and run. So the text of each is checked with no Cargo at hand. `tests/whole.rs` of
//! `hgl_rust` holds the text to what the transpiler writes for the modules beside it.

// What the head of a generated crate allows, and its style is not checked.
#![allow(unused, non_snake_case, missing_docs, clippy::all)]

use std::sync::Arc;

use hgl_engine::Wiring;
use hgl_test_host::{published, simulate};
use hgl_value_rules::temporal::Duration;

// Each crate of the program is a module here, and names the others from this root.
include!("goldens/listed_enums/listed_enums.inc");

/// FN-3, FMT-6, #5776: one graph formats a list of each `Side`. Their members have the same
/// place, and each list has the text of its own module.
#[test]
fn each_list_has_the_text_of_its_own_enum() {
    let mut wiring = Wiring::new();
    let span = wiring.replay(vec![(0, Duration::from_micros(1_000_000))]);
    let result = m::both(&mut wiring, span);
    assert!(wiring.failure().is_none());
    wiring.result(result);
    let mut texts = Vec::new();
    simulate(&Arc::new(wiring.plan()), |_, run| {
        texts.extend(published::<hgl_engine::types::Str>(run));
    })
    .expect("the run ends normally");
    // A record writes a text as its literal.
    assert_eq!(texts, [r#""1s [buy]1s [sell]""#]);
}
