//! Each layer names only the layers that the table of `src/lib.rs` allows it.

use std::path::Path;

/// A layer and the layers that it may name.
const LAYERS: &[(&str, &[&str])] = &[
    ("wire", &[]),
    ("frame", &["wire"]),
    ("link", &["wire"]),
    ("mux", &["wire"]),
    ("codec", &["wire"]),
    ("feed", &["codec"]),
    ("image", &["codec"]),
    ("locator", &["wire"]),
];

/// The names of layers in `text`, outside of its comments, that `layer` may not
/// use. A layer is always named by its whole path, `crate::wire`, so a path
/// that names several at once, `crate::{…}`, is refused where it holds one.
fn breaches(layer: &str, allowed: &[&str], text: &str) -> Vec<String> {
    let code: String = text
        .lines()
        .map(|l| l.split("//").next().unwrap_or_default())
        .flat_map(|l| l.chars().chain(['\n']))
        .filter(|c| !c.is_whitespace())
        .collect();
    let mut found = Vec::new();
    for (at, _) in code.match_indices("crate::") {
        let path = &code[at + "crate::".len()..];
        let named = path.split(';').next().unwrap_or_default();
        for (other, _) in LAYERS {
            let direct = path.starts_with(&format!("{other}::")) || named == *other;
            let grouped = path.starts_with('{')
                && named
                    .split(['{', '}', ','])
                    .any(|n| n.split("::").next() == Some(other));
            if *other != layer && (grouped || direct && !allowed.contains(other)) {
                found.push(format!("{layer} names {other}"));
            }
        }
    }
    found
}

/// The text of every file of a layer: `src/LAYER.rs` and `src/LAYER/`.
fn sources(layer: &str) -> String {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut text =
        std::fs::read_to_string(src.join(format!("{layer}.rs"))).expect("a layer's file");
    let mut dirs = vec![src.join(layer)];
    while let Some(dir) = dirs.pop() {
        let Ok(entries) = std::fs::read_dir(dir) else {
            continue;
        };
        for entry in entries {
            let path = entry.expect("an entry").path();
            if path.is_dir() {
                dirs.push(path);
            } else {
                text += &std::fs::read_to_string(path).expect("a source file");
            }
        }
    }
    text
}

#[test]
fn each_layer_names_only_those_below_it() {
    for (layer, allowed) in LAYERS {
        assert_eq!(breaches(layer, allowed, &sources(layer)), [""; 0]);
    }
}

#[test]
fn the_table_has_every_layer() {
    let lib = include_str!("../src/lib.rs");
    let declared: Vec<_> = lib
        .lines()
        .filter_map(|l| l.strip_prefix("pub mod ")?.strip_suffix(';'))
        .collect();
    let mut listed: Vec<_> = LAYERS.iter().map(|(layer, _)| *layer).collect();
    listed.sort_unstable();
    assert_eq!(declared, listed);
}

#[test]
fn a_breach_is_found_however_it_is_written() {
    let mux = |text| breaches("mux", &["wire"], text);
    assert_eq!(
        mux("use crate::wire::Reader; use crate::{Error, Time}; // crate::link::A"),
        [""; 0]
    );
    assert_eq!(mux("use crate::link::Link;"), ["mux names link"]);
    assert_eq!(mux("use crate::link;"), ["mux names link"]);
    assert_eq!(mux("let a = crate :: frame :: Frame;"), ["mux names frame"]);
    assert_eq!(mux("use crate::{Error, feed::Feed};"), ["mux names feed"]);
}
