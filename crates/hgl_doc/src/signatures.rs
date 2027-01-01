//! Renders SDOC-4 signatures using the destination of each resolved
//! reference on the current page.

use hgl_diagnostics::Location;

use crate::markdown::escaped;
use crate::view::{SignaturePart, WrittenSignature};

/// Renders a checked header, preserving its spelling and whitespace.
pub(crate) fn render(
    signature: &WrittenSignature,
    link: impl Fn(Location) -> Option<String>,
) -> String {
    let mut output = String::new();
    for part in signature {
        match part {
            SignaturePart::Text(text) => output.push_str(&escaped(text)),
            SignaturePart::Reference { target, text } => {
                if let Some(href) = target.and_then(&link) {
                    output.push_str(&format!(
                        "<a href=\"{}\">{}</a>",
                        escaped(&href),
                        escaped(text),
                    ));
                } else {
                    output.push_str(&escaped(text));
                }
            }
        }
    }
    output
}
