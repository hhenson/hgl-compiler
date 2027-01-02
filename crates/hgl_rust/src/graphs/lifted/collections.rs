//! FN-6. Sets, dictionaries and lists that grow in a lifted call: an argument, the result,
//! and core's `len` and `has` of one (COLL-5). Part of `graphs::lifted`, which writes the node.
//!
//! A value function takes an indexed snapshot of a set or a dictionary, and the elements of a
//! list, as any value code does.
//! `len` and `has` read the engine's own, so that a tick costs no copy:
//!
//! ```text
//! total(book)      let Some(p0) = p0.value().map(|held| held.entries().collect::<Entries<_, _>>())
//! has(book, id)    let Some(p0) = p0.value()
//! ```

use hgl_analyser::Type;
use hgl_diagnostics::Location;
use hgl_lower::operations::OperationId;
use hgl_lower::wire::{Admits, Lifted};

use super::{Ports, Writer};
use crate::collections::{Entries, Keyed, listed, listed_length};
use crate::natives;
use crate::nodes::ordinary_type;

impl Writer<'_> {
    /// The Rust type of the connection of the set or the dictionary `input`, and what the
    /// node reads of its port `slot` for a parameter of the type `taken`: an `Option`, with
    /// nothing while the call is held back. Lowering's `admit` says what holds it back (FN-11).
    /// `None` for any other connection.
    pub(super) fn collection_port(
        &self,
        slot: usize,
        taken: &Type,
        admit: &Admits,
        in_place: bool,
    ) -> Option<(String, String)> {
        let program = self.lowered.program;
        let input = &admit.input;
        let port = format!("p{slot}");
        if let Some(keyed) = Keyed::of(program, input).filter(|_| !admit.holds_back) {
            let each = match keyed {
                Keyed::Set(_) => "members",
                Keyed::Dict(..) => "entries",
                // `ports` reads a list after the guards, as that can fail (TIME-1).
                Keyed::List(_) => "",
            };
            let read = if in_place || (taken == input && each.is_empty()) {
                format!("{port}.value()")
            } else if taken == input {
                let ty = ordinary_type(program, taken)?;
                format!("{port}.value().map(|held| held.{each}().collect::<{ty}>())")
            } else {
                return None;
            };
            return Some((keyed.endpoint(), read));
        }
        // FN-11, LIFT-11. Lowering says that an entry which is there in part holds the call
        // back. Without that a read of it would have to fail, which is not written.
        let entries = Entries::of(program, input).filter(|_| admit.holds_back)?;
        let read = if in_place {
            format!("{port}.value().filter(|_| {port}.all_whole())")
        } else if taken == input && ordinary_type(program, taken) == Some(entries.value()) {
            format!("{port}.wholes().map(::hgl_engine::collections::dict)")
        } else {
            return None;
        };
        Some((entries.endpoint(), read))
    }

    /// The Rust type of the output for a result of the type `ty`. A set or a dictionary is
    /// published whole, so that its readers find what changed (TIME-7).
    pub(super) fn lifted_result(&mut self, ty: &Type, at: Location, ports: &mut Ports) -> String {
        if let Some(keyed) = Keyed::of(self.lowered.program, ty) {
            let [replace, _] = keyed.publishes();
            ports.publish = Some((replace, keyed.sequence()));
            return keyed.endpoint();
        }
        let program = self.lowered.program;
        if let Some(entries) = Entries::of(program, ty)
            && ordinary_type(program, ty) == Some(entries.value())
        {
            ports.publish = Some(("replace_wholes", ".into_vec()"));
            return entries.endpoint();
        }
        self.lifted_type(ty, at)
    }

    /// COLL-1 to COLL-3, COLL-5. A lifted `len` or `has` of a set or a dictionary that a
    /// connection carries, or a `len` of a list that grows. `None` for any other call.
    pub(in crate::graphs) fn collection_question(
        &mut self,
        lifted: &Lifted,
        id: OperationId,
        name: &str,
    ) -> Option<String> {
        let length = natives::is_length(id);
        if !length && !natives::is_membership(id) {
            return None;
        }
        let first = lifted.call.inputs.first()?;
        let admit = lifted.admits.get(first.written?)?.as_ref()?;
        let held = &admit.input;
        let key = match held {
            Type::Set(key) | Type::Dict { key, .. } => Some(&**key),
            ty if length && listed(self.lowered.program, ty).is_some() => None,
            _ => return None,
        };
        let (endpoint, _) = self.collection_port(0, held, admit, true)?;
        let types: Vec<&Type> = std::iter::once(held)
            .chain(key.filter(|_| !length))
            .collect();
        let Some(ports) = self.ports_as(lifted, name, &types, true) else {
            return Some(String::new());
        };
        let (result, body) = match ports.arguments.get(1) {
            Some(key) => ("bool", format!("p0.has(&{key})")),
            None if let Some(element) = listed(self.lowered.program, held) => {
                let length = unset_fails(&listed_length("p0", element));
                (
                    "i64",
                    format!("i64::try_from({length}).unwrap_or(i64::MAX)"),
                )
            }
            None => (
                "i64",
                "i64::try_from(p0.size()).unwrap_or(i64::MAX)".to_owned(),
            ),
        };
        let call = format!("{name}:{endpoint}:{}", ports.shape);
        Some(self.adapt(ports, name, &call, lifted.at, Some(result), &body))
    }
}

/// TIME-1, GEN-21. The Rust of `read`, an `Option`, in a lifted call: one that gives nothing
/// fails the node.
pub(super) fn unset_fails(read: &str) -> String {
    format!("{read}.ok_or_else(|| Fault::new(\"value.unset_read\", Self::DESC.at))?")
}
