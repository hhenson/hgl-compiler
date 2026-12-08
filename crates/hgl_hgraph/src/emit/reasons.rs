//! hgraph limitations when printing lowered selection graphs.
use hgl_lower::reasons::Reason;

/// CAP-1: hgraph cannot keep a capability as an ordinary child configuration.
pub(super) const CHILD_CAPABILITY: Reason = Reason {
    name: "CHILD_CAPABILITY",
    text: "a `{name}` read as configuration of a selected branch",
    rule: "CAP-1",
    issue: 1042,
};

/// Selection refusals specific to this target.
#[cfg(test)]
const SELECTION: &[&Reason] = &[&CHILD_CAPABILITY];

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    // Check the named refusals at their production call sites. Check both
    // directions so an unlisted reason cannot skip the tracker check.
    #[test]
    fn selection_catalogues_match_their_refusal_sites() {
        for (catalogue, source) in [
            (
                hgl_lower::reasons::SELECTION,
                include_str!("../../../hgl_lower/src/selection.rs"),
            ),
            (SELECTION, include_str!("control.rs")),
        ] {
            let referenced: BTreeSet<_> = source
                .match_indices("reasons::")
                .filter_map(|(at, prefix)| {
                    let name = source[at + prefix.len()..]
                        .split(|c: char| !c.is_ascii_uppercase() && c != '_')
                        .next()?;
                    (!name.is_empty()).then_some(name)
                })
                .collect();
            let names: BTreeSet<_> = catalogue.iter().map(|reason| reason.name).collect();
            assert_eq!(names.len(), catalogue.len(), "duplicate selection reason");
            assert_eq!(names, referenced);
        }
    }

    // The caller supplies current issue numbers from the tracker. Ordinary
    // workspace tests can run offline and without tracker credentials.
    #[test]
    #[ignore = "requires a current HGL_OPEN_COMPILER_ISSUES list from the issue tracker"]
    fn selection_reasons_track_open_issues() {
        let open = std::env::var("HGL_OPEN_COMPILER_ISSUES")
            .expect("space-separated open compiler issue numbers");
        let open: BTreeSet<u32> = open
            .split_whitespace()
            .map(|n| n.parse().expect("an issue number"))
            .collect();
        for reason in hgl_lower::reasons::SELECTION.iter().chain(SELECTION) {
            assert!(
                open.contains(&reason.issue),
                "{} refers to closed or missing issue #{}",
                reason.name,
                reason.issue
            );
        }
    }
}
