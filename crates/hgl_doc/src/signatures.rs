//! Renders a view's signature text and links the supplied SDOC-4
//! reference sites in the same source scope as comment references.

use crate::markdown::escaped;
use crate::view::{SignaturePart, WrittenSignature};

/// Renders a checked header, preserving its spelling and whitespace.
pub(crate) fn render(
    signature: &WrittenSignature,
    link: impl Fn(&str) -> Option<String>,
) -> String {
    let mut output = String::new();
    for part in signature {
        match part {
            SignaturePart::Text(text) => output.push_str(&escaped(text)),
            SignaturePart::Reference { name, text } => {
                if let Some(href) = link(name) {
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
