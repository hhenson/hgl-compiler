//! Source identities for test results and the core gate's parser inventory.

use hgl_source::{FileId, SourceMap};
use serde::{Deserialize, Serialize};

/// A written case, independent of a run's file numbers and printed labels.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CaseSite {
    /// Module or application path.
    pub module: String,
    /// Test name or rejection owner (TST-15, TST-21).
    pub name: String,
    /// Where the case is declared.
    pub place: Place,
}

/// One-based source coordinates.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Place {
    /// Display path.
    pub file: String,
    /// Source line.
    pub line: u64,
    /// Unicode scalar column.
    pub column: u64,
}

impl Place {
    pub(crate) fn new(sources: &SourceMap, file: FileId, start: u32) -> Self {
        let source = sources.file(file);
        let at = source.line_col(start);
        Self {
            file: source.name().into(),
            line: at.line,
            column: at.column,
        }
    }
}
