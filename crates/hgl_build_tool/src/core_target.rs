//! What the checks of core's suites know of a target: the word that names it
//! and the cases it does not pass yet. A second target is another arm of each
//! function here.

use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use clap::ValueEnum;
use regex::Regex;

/// A target that core's suites run on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub(crate) enum CoreTarget {
    Hgraph,
}

static HGRAPH_UNSUPPORTED: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^.+\.hgl:\d+:\d+: the hgraph target does not write (.+) yet$")
        .expect("target gap regex")
});

impl CoreTarget {
    /// The target's word, as `hgl test --target` takes it and as the first
    /// line of a record names it.
    pub(crate) fn word(self) -> &'static str {
        match self {
            Self::Hgraph => "hgraph",
        }
    }

    /// The target of that word.
    pub(crate) fn of(word: &str) -> Option<Self> {
        Self::value_variants()
            .iter()
            .copied()
            .find(|target| target.word() == word)
    }

    /// The list of the cases the target does not pass yet.
    pub(crate) fn unsupported_cases(self) -> PathBuf {
        let list = match self {
            Self::Hgraph => "../hgl_hgraph/ci/unsupported_cases.toml",
        };
        Path::new(env!("CARGO_MANIFEST_DIR")).join(list)
    }

    /// The form the target does not write, where `detail` of a case not run
    /// reports one at its place in the source.
    pub(crate) fn gap(self, detail: &str) -> Option<&str> {
        let unsupported = match self {
            Self::Hgraph => &HGRAPH_UNSUPPORTED,
        };
        Some(unsupported.captures(detail)?.get(1)?.as_str())
    }
}
