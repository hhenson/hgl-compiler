//! UNIT-1, UNIT-3, UNIT-14: assemble the specification's modules with
//! their parts, imports and applications for both corpus checks.

use super::{Sample, split_lines};
use std::collections::BTreeMap;

/// The module path and part name on a sample's `module` line.
pub fn header(text: &str) -> (String, Option<String>) {
    let line = split_lines(text.trim_start_matches('\u{feff}').trim_start())
        .into_iter()
        .next()
        .unwrap_or("");
    let mut words = line.split_whitespace();
    assert_eq!(words.next(), Some("module"), "{line}");
    let path = words.next().unwrap_or("").to_string();
    let part = match (words.next(), words.next()) {
        (Some("part"), Some(part)) => Some(part.to_string()),
        _ => None,
    };
    (path, part)
}

/// Examples that import another example of their own document: the
/// document, the importing module and the module it imports.
const IMPORTS_BESIDE: &[(&str, &str, &str)] = &[
    // GEN-4d and GEN-49 use price and its argument types across modules.
    (
        "hgl_spec/spec/language/generics-and-operators.md",
        "examples.price_of_bond",
        "examples.price_rule",
    ),
    (
        "hgl_spec/spec/language/generics-and-operators.md",
        "examples.price_of_bond",
        "examples.price_bond",
    ),
    (
        "hgl_spec/spec/language/generics-and-operators.md",
        "examples.loan_prices",
        "examples.price_rule",
    ),
    (
        "hgl_spec/spec/language/generics-and-operators.md",
        "examples.loan_prices",
        "examples.loans",
    ),
    (
        "hgl_spec/spec/language/generics-and-operators.md",
        "examples.desk_prices",
        "examples.price_rule",
    ),
    (
        "hgl_spec/spec/language/generics-and-operators.md",
        "examples.desk_prices",
        "examples.loans",
    ),
    (
        "hgl_spec/spec/language/generics-and-operators.md",
        "examples.fund_prices",
        "examples.price_rule",
    ),
    (
        "hgl_spec/spec/language/generics-and-operators.md",
        "examples.options",
        "examples.instruments",
    ),
    (
        "hgl_spec/spec/language/generics-and-operators.md",
        "examples.rooms",
        "examples.shapes",
    ),
    (
        "hgl_spec/spec/language/errors-and-diagnostics.md",
        "examples.desk",
        "examples.orders",
    ),
];

/// Examples whose document shows them compiled together with applications:
/// the document, the module and the applications. Of UNIT-14's two modules,
/// one has an entry whose setting the application gives, and the other an
/// operator for which the application declares a candidate. The text has that
/// candidate rejected, with no annotation (UNIT-16): the compiler accepts it
/// until #5575, whose change states the rejection in `example_lists.toml`.
const APPLICATIONS_BESIDE: &[(&str, &str, &[&str])] = &[
    (
        "hgl_spec/spec/language/units-and-names.md",
        "examples.sessions",
        &["examples.sessions.fast"],
    ),
    (
        "hgl_spec/spec/language/units-and-names.md",
        "examples.charges",
        &["examples.charges.retail"],
    ),
];

/// The number of files in the primary module and all inputs of its program.
pub type Group<'a> = (usize, Vec<(&'a str, &'a str)>);

/// The programs formed by the example modules in their documents.
pub fn programs<'a>(samples: &'a [Sample], applications: &'a [Sample]) -> Vec<Group<'a>> {
    // The samples of each document's each module, together.
    let mut groups: BTreeMap<(String, String), Vec<&Sample>> = BTreeMap::new();
    for sample in samples {
        // `origin` is `document:line`.
        let document = sample.origin.rsplit_once(':').unwrap().0.to_string();
        let (path, _) = header(&sample.text);
        groups.entry((document, path)).or_default().push(sample);
    }

    let mut programs: Vec<Vec<&Sample>> = Vec::new();
    for group in groups.into_values() {
        let parts: Vec<Option<String>> =
            group.iter().map(|sample| header(&sample.text).1).collect();
        let named = parts.iter().flatten().count();
        // Files of one module: at most one unnamed, the rest parts.
        if group.len() > 1 && named + 1 >= group.len() {
            programs.push(group);
        } else {
            // Separate examples that happen to use one module name.
            programs.extend(group.into_iter().map(|sample| vec![sample]));
        }
    }

    let mut groups = Vec::new();
    for program in &programs {
        let mut files: Vec<(&str, &str)> = program
            .iter()
            .map(|sample| (sample.origin.as_str(), sample.text.as_str()))
            .collect();
        let (first_file, first_text) = files[0];
        let path = first_file.rsplit_once(':').expect("example origin").0;
        let (module, _) = header(first_text);
        // An example that imports another of its document's examples is
        // analysed beside it (UNIT-3, ERR-16).
        let imports: Vec<&str> = IMPORTS_BESIDE
            .iter()
            .filter(|(file, name, _)| *file == path && *name == module)
            .map(|(_, _, imported)| *imported)
            .collect();
        for name in &imports {
            let imported = samples
                .iter()
                .find(|sample| {
                    sample
                        .origin
                        .rsplit_once(':')
                        .is_some_and(|(file, _)| file == path)
                        && header(&sample.text).0 == *name
                })
                .unwrap_or_else(|| panic!("{module} imports the example {name}"));
            files.push((&imported.origin, &imported.text));
        }
        let beside = APPLICATIONS_BESIDE
            .iter()
            .filter(|(file, name, _)| *file == path && *name == module)
            .flat_map(|(_, _, names)| names.iter());
        for name in beside {
            let application = applications
                .iter()
                .find(|sample| {
                    sample
                        .origin
                        .rsplit_once(':')
                        .is_some_and(|(file, _)| file == path)
                        && sample.text.split_whitespace().nth(1) == Some(*name)
                })
                .unwrap_or_else(|| panic!("{module} is shown with the application {name}"));
            files.push((&application.origin, &application.text));
        }
        groups.push((program.len(), files));
    }
    groups
}
