use crate::structs::{UnknownStruct, is};

/// EXPR-34.8, TIME-9a.2: rows are the struct held, columns the one asked.
/// `Shape` and `Flat : Shape` are abstract; `Round : Shape` and
/// `Square : Flat` are not.
#[test]
fn an_abstract_struct_answers_only_for_its_parents() {
    let (yes, no, open) = (Ok(true), Ok(false), Err(UnknownStruct));
    let structs = ["Shape", "Flat", "Round", "Square"];
    let inherits = |of: &str, from: &str| {
        matches!(
            (of, from),
            ("Flat" | "Round" | "Square", "Shape") | ("Square", "Flat")
        )
    };
    let table = [
        [yes, open, open, open],
        [yes, yes, no, open],
        [yes, no, yes, no],
        [yes, yes, no, yes],
    ];
    for (held, answers) in structs.into_iter().zip(table) {
        let abstract_struct = |of| matches!(of, "Shape" | "Flat");
        let asked = structs.map(|target| is(held, target, inherits, abstract_struct));
        assert_eq!(asked, answers, "{held}");
    }
}
