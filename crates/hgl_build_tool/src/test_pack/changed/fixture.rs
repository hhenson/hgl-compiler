//! Compiled libtest fixtures for the changed-case pack and runner.

use std::fs;
use std::path::Path;

#[test]
fn selected() -> std::io::Result<()> {
    if Path::new("changed-test-fixture-input").is_file() {
        fs::write("changed-test-fixture-output", "selected")?;
    }
    Ok(())
}

#[test]
#[ignore = "a \"quoted\" reason\nwith a newline"]
fn ignored() {
    panic!("ignored fixture should never run");
}

#[test]
fn earlier_in_discovery_order() {
    assert_eq!(helper(), 1);
}

fn helper() -> usize {
    1
}

#[test]
#[ignore = "a \"quoted\" reason"]
fn earlier_ignored() {
    panic!("ignored fixture should never run");
}

mod twin {
    #[test]
    #[ignore = "has the name of another ignored test"]
    fn ignored() {
        panic!("ignored fixture should never run");
    }
}
