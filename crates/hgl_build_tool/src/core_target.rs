//! What the checks of core's suites know of a target: the word that names it
//! and the cases it does not pass yet. Another target is another arm of each
//! function here.

use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use clap::ValueEnum;
use regex::Regex;

/// A target that writes records, and that core's suites run on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub(crate) enum CoreTarget {
    Hgraph,
    /// A record can name it, but no suite runs on it yet, so `check-core` does
    /// not offer it (#3041).
    #[value(skip)]
    HglRust,
}

static HGRAPH_UNSUPPORTED: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^.+\.hgl:\d+:\d+: the hgraph target does not write (.+) yet$")
        .expect("target gap regex")
});

impl CoreTarget {
    /// Every target. `value_variants` leaves out those that are skipped.
    const ALL: [Self; 2] = [Self::Hgraph, Self::HglRust];

    /// The target's word, as `hgl test --target` takes it and as the first
    /// line of a record names it.
    pub(crate) fn word(self) -> &'static str {
        match self {
            Self::Hgraph => "hgraph",
            Self::HglRust => "hgl-rust",
        }
    }

    /// The target of that word.
    pub(crate) fn of(word: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|target| target.word() == word)
    }

    /// The list of the cases the target does not pass yet.
    pub(crate) fn unsupported_cases(self) -> PathBuf {
        let list = match self {
            Self::Hgraph => "../hgl_hgraph/ci/unsupported_cases.toml",
            Self::HglRust => "../../runtime/rust/ci/unsupported_cases.toml",
        };
        Path::new(env!("CARGO_MANIFEST_DIR")).join(list)
    }

    /// The form the target does not write, where `detail` of a case not run
    /// reports one at its place in the source.
    pub(crate) fn gap(self, detail: &str) -> Option<&str> {
        let unsupported = match self {
            Self::Hgraph => &HGRAPH_UNSUPPORTED,
            // Nothing writes HGL for it yet.
            Self::HglRust => return None,
        };
        Some(unsupported.captures(detail)?.get(1)?.as_str())
    }
}

#[cfg(test)]
mod tests {
    use clap::{CommandFactory, Parser};

    use super::*;
    use crate::Arguments;

    /// hgl-rust is a target of a record, and none that a suite can run on.
    #[test]
    fn check_core_offers_no_target_that_runs_no_suite() {
        let mut command = Arguments::command();
        let check_core = command.find_subcommand_mut("check-core").unwrap();
        let help = check_core.render_long_help().to_string();
        assert!(help.contains("hgraph"), "{help}");
        assert!(!help.contains("hgl-rust"), "{help}");
        let parsed = |target| {
            Arguments::try_parse_from(["tool", "check-core", "hgl", "core", "--target", target])
        };
        assert!(parsed("hgraph").is_ok());
        assert!(parsed("hgl-rust").is_err());
    }

    #[test]
    fn every_target_is_found_by_its_word_and_has_a_list() {
        for target in CoreTarget::ALL {
            assert_eq!(CoreTarget::of(target.word()), Some(target));
            crate::core_gate::pending_cases(target).unwrap();
        }
        assert_eq!(CoreTarget::of("elsewhere"), None);
    }
}
