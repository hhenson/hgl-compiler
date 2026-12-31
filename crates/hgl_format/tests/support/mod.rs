//! What several test programs of this crate share.

use hgl_diagnostics::{Diagnostics, render};
use hgl_format::{Options, Outcome, format};
use hgl_parser::Limits;
use hgl_source::SourceMap;

/// `text` after one run of the formatter at the usual width. `name` is the
/// file's name in a report.
pub fn formatted_once(name: &str, text: &str) -> String {
    let mut sources = SourceMap::new();
    let file = sources.add(name, text).unwrap();
    let mut diagnostics = Diagnostics::new();
    let options = Options::default();
    match format(&sources, file, options, Limits::DEFAULT, &mut diagnostics) {
        Ok(Outcome::Unchanged) => text.to_string(),
        Ok(Outcome::Changed(result)) => result,
        other => panic!(
            "{name}: {other:?}\n{}",
            render::to_string(&sources, &diagnostics)
        ),
    }
}
