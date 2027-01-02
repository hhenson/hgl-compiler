//! Programs whose generated text is kept whole. A test of `hgl_rust_driver` compiles that text
//! and runs its graphs, so what they do is checked with no Cargo at hand.

use std::fmt::Write as _;

use crate::tests::written;

/// `text`, whose crates are modules of one crate: a path to the crate `name`, which starts
/// with `::`, starts with `crate::` instead.
fn within(text: &str, name: &str) -> String {
    let path = format!("::{name}::");
    let mut made = String::new();
    let mut parts = text.split(&path);
    made.push_str(parts.next().unwrap());
    for part in parts {
        // A longer path that only holds the name stays as it is.
        let longer = |last: char| last.is_alphanumeric() || last == '_' || last == '>';
        if !made.ends_with(longer) {
            made.push_str("crate");
        }
        made.push_str(&path);
        made.push_str(part);
    }
    made
}

/// The program `name` of the driver's goldens, of the files `modules`, is written as its
/// `.inc` says, with each crate as a module. It is no `.rs`, which a formatter would change.
fn is_kept(name: &str, modules: &[&str]) {
    let goldens = match name {
        "printed_once" => hgl_test_paths::path!("CARGO_MANIFEST_DIR")
            .join("../hgl_rust_driver/tests/goldens/printed_once"),
        "listed_enums" => hgl_test_paths::path!("CARGO_MANIFEST_DIR")
            .join("../hgl_rust_driver/tests/goldens/listed_enums"),
        _ => unreachable!("a whole-program golden"),
    };
    let read = |file: &str| {
        let text = std::fs::read_to_string(goldens.join(file)).unwrap();
        text.replace("\r\n", "\n")
    };
    let sources: Vec<_> = modules
        .iter()
        .map(|module| (format!("{module}.hgl"), read(&format!("{module}.hgl"))))
        .collect();
    let files: Vec<_> = sources
        .iter()
        .map(|(file, text)| (&**file, &**text))
        .collect();
    let (output, said) = written(&files);
    assert_eq!(said, [""; 0]);
    let mut whole = String::new();
    for (file, made) in output.files.iter().zip(&output.crates) {
        // The attributes and the heading can stand only at the start of a crate.
        let (_, text) = file.text.split_once("Do not edit.\n").unwrap();
        let mut text = text.replace("crate::", &format!("crate::{}::", made.name));
        for other in &output.crates {
            text = within(&text, &other.name);
        }
        let _ = writeln!(whole, "pub mod {} {{\n{text}}}", made.name);
    }
    let kept = format!("{name}.inc");
    assert!(whole == read(&kept), "`{kept}` has to be:\n{whole}");
}

/// CTRL-5, FN-3, DBG-2: where a later branch has work of its own, the engine wires the
/// branches in order. `tests/printed_once.rs` of the driver runs it.
#[test]
fn the_program_that_prints_once() {
    is_kept("printed_once", &["printed_once"]);
}

/// FN-3, FMT-6: two enums of one name, whose members have the same places, are each the text
/// of their own module. `tests/listed_enums.rs` of the driver runs it.
#[test]
fn the_program_with_two_enums_of_one_name() {
    is_kept("listed_enums", &["left", "right", "m"]);
}
