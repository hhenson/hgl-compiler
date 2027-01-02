//! Render SDOC-4 headers from the analyser's classified name sites.
//! The documentation stage supplies links for references it can resolve.

use hgl_analyser::written::{Item, NameClass};
use hgl_diagnostics::Location;
use hgl_source::Span;

use super::line_endings;

/// A written signature, with binding sites already excluded from linking.
pub(crate) type WrittenSignature = Vec<SignaturePart>;

/// One plain stretch of a signature or a name that can link (SDOC-4).
pub(crate) enum SignaturePart {
    /// Text to show as written.
    Text(String),
    /// A name that may resolve in the declaration's source scope.
    Reference {
        /// The resolved declaration, independent of the page that displays it.
        target: Option<Location>,
        /// The original spelling and trivia.
        text: String,
    },
}

/// Split the original spelling before normalizing line endings so that
/// byte offsets still address the source, including qualified-name trivia.
pub(super) fn read<'a>(
    item: &Item,
    slice: impl Fn(Span) -> &'a str + Copy,
    resolve: impl Fn(&str, Span) -> Option<Location>,
) -> WrittenSignature {
    let mut parts = Vec::new();
    let mut from = item.header.start;
    for name in &item.names {
        if name.class != NameClass::Reference {
            continue;
        }
        let plain = slice(Span::new(from, name.span.start));
        let plain = if from == item.header.start {
            plain.trim_start()
        } else {
            plain
        };
        if !plain.is_empty() {
            parts.push(SignaturePart::Text(line_endings(plain)));
        }
        parts.push(SignaturePart::Reference {
            target: resolve(
                &name.parts.iter().copied().map(slice).collect::<String>(),
                name.span,
            ),
            text: line_endings(slice(name.span)),
        });
        from = name.span.end;
    }
    let tail = slice(Span::new(from, item.header.end));
    let tail = if from == item.header.start {
        tail.trim()
    } else {
        tail.trim_end()
    };
    if !tail.is_empty() {
        parts.push(SignaturePart::Text(line_endings(tail)));
    }
    parts
}
