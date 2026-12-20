//! Services and adaptors, stage 1a (hgl-compiler#1994): the constructs
//! the parser reads and this analyser does not check yet.
//!
//! ```text
//! body store --[services::unsupported]--> one diagnostic per construct
//! ```
//!
//! The builder records each interface, adaptor, native adaptor, `bind`,
//! interface reference and assignment to a qualified name that a file
//! holds, the outermost of each nest (`body::ServiceConstruct`).
//! This pass reports each once, with a local code, so that `hgl check`
//! of a file that uses them fails cleanly. Their meaning is checked by
//! hgl-compiler#1995 (interfaces, clients, adaptors) and #1996 (channels,
//! native adaptors, `bind`), which replace these reports.
//!
//! A construct inside an item a TST-13 rejection case omits is not part
//! of the surviving source, so it is reported only by the check that
//! restores that item.

use hgl_diagnostics::{Category, Diagnostics, Location};
use hgl_source::Span;

use crate::body::{BodyStore, ServiceKind};
use crate::{codes, local_error};

/// Reports every construct of the services chapter in `store`'s files,
/// but those inside an omitted item: `omitted[i]` lists the spans of the
/// items omitted from the store's file `i` (TST-13).
pub(crate) fn unsupported(store: &BodyStore, omitted: &[&[Span]], diagnostics: &mut Diagnostics) {
    for (index, header) in store.files.iter().enumerate() {
        let omit = omitted.get(index).copied().unwrap_or_default();
        for construct in &header.services {
            let span = construct.span;
            if omit
                .iter()
                .any(|item| item.start <= span.start && span.end <= item.end)
            {
                continue;
            }
            let (what, rule) = match construct.kind {
                ServiceKind::Interface => ("an interface's declaration", "SVC-2"),
                ServiceKind::Adaptor => ("an adaptor's declaration", "SVC-10"),
                ServiceKind::NativeAdaptor => ("a native adaptor's declaration", "SVC-30"),
                ServiceKind::Bind => ("a `bind`", "SVC-11"),
                ServiceKind::InterfaceReference => ("an interface reference", "SVC-3a"),
                ServiceKind::QualifiedAssignment => ("an assignment to a qualified name", "SVC-10"),
            };
            diagnostics.emit(local_error(
                Category::Module,
                codes::local::SERVICES_UNSUPPORTED,
                Location::new(header.file, construct.span),
                format!("{what} is not supported yet (hgl-compiler#1995)"),
                rule,
            ));
        }
    }
}
