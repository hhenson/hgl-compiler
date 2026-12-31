//! Channels inside an adaptor's body: where one is called (SVC-13), and
//! what is read through its name (SVC-17, SVC-32, SVC-33, SVC-48). Part
//! of the typing pass ([`super`]). How its arrivals are received and what
//! status one is given is [`super::receiving`]'s. What a channel is
//! declared as, and where a status is assigned, is [`crate::channels`]'s;
//! how many sites call one is [`crate::channel_sites`]'s.

use crate::values::operands::SourceOperands;
use hgl_diagnostics::{Category, Location};

use super::operands::SourceUse;
use super::services::core_type;
use super::{Typer, Written};
use crate::body::{Slot, TokenSite};
use crate::channels::{STATUS, called};
use crate::hir::ServiceMember;
use crate::program::DeclarationKind;
use crate::services::signature_of;
use crate::types::Type;
use crate::{codes, local_error};

/// A channel: its module and its declaration there.
type Id = (usize, usize);

#[cfg(test)]
thread_local! {
    /// Body walks for channel member lookup during typing.
    pub(crate) static CHANNEL_SCANS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

impl Typer<'_> {
    // ---- Calls ----

    /// True where `node` is written in the body of the adaptor being
    /// read, an anonymous function in it included.
    pub(super) fn in_adaptor_body(&self, node: Written<'_>) -> bool {
        self.env.declaration.kind == DeclarationKind::Adaptor
            && node.owner == self.env.declaration.typing_owner()
            && node.body().parents.root(node.used.term) == Some(Slot::Body)
    }

    /// SVC-13 item 1: "A channel is called only in an adaptor's body, and
    /// in no function that the body calls or writes, an anonymous one
    /// included." Reports a call of the channel `name` that stands
    /// anywhere else; true where it stands.
    pub(super) fn channel_call_stands(&mut self, name: &TokenSite, call: &SourceUse) -> bool {
        let inside = self.in_adaptor_body(call.view());
        if inside && self.env.anonymous.is_none() {
            return true;
        }
        let why = if inside {
            "in no function the body writes"
        } else {
            "in no other function: a client goes through a service of an adaptor that calls it"
        };
        self.results.diagnostics.emit(local_error(
            Category::Type,
            codes::local::CHANNEL_CALL,
            Location::new(self.env.file, name.span),
            format!(
                "`{}` is a channel, called only in an adaptor's body itself, and {why}",
                name.text
            ),
            "SVC-13",
        ));
        false
    }

    // ---- What is read through a channel's name ----

    /// `wire.send`, `wire.status` and `wire.error` in an adaptor's body:
    /// the member `name` of `channel` (SVC-48). `sent` is the type of
    /// what is sent on it, where the adaptor serves it. The message says
    /// why there is no such member.
    pub(super) fn channel_member(
        &self,
        channel: Id,
        name: &str,
        sent: Option<Type>,
    ) -> Result<(ServiceMember, Type), String> {
        let program = self.env.program;
        let declared = &program.modules[channel.0].declarations[channel.1].name;
        let reader = &self.env.declaration.name;
        let calls = self.calls_channel(channel);
        let parameter = signature_of(program, channel).and_then(crate::services::sent);
        // Items 1 and 2: `status` and `error` are of the instance the
        // adaptor calls, and the parameter's name of the one it serves.
        if calls && name == STATUS {
            let status = core_type(program, "channel_status");
            return Ok((ServiceMember::Status, status));
        }
        if calls && name == "error" {
            return Ok((ServiceMember::Error, Type::Error));
        }
        if let Some(sent) = &sent
            && parameter.is_some_and(|parameter| parameter.name == name)
        {
            return Ok((ServiceMember::Sent, sent.clone()));
        }
        let mut has = Vec::new();
        if calls {
            has.push("`status` and `error`, of the instance it calls".to_string());
        }
        if sent.is_some()
            && let Some(parameter) = parameter
        {
            has.push(format!("`{}`, what is sent on it", parameter.name));
        }
        Err(if sent.is_none() && !calls {
            format!("`{reader}` neither serves nor calls `{declared}`, and reads no member of it")
        } else if name == STATUS {
            format!("the status of `{declared}`, which `{reader}` serves, is assigned and not read")
        } else if has.is_empty() {
            format!("`{declared}` has no parameter, and gives an adaptor that serves it nothing")
        } else {
            format!(
                "`{declared}` has no member `{name}`: `{reader}` reads {}",
                has.join(", and ")
            )
        })
    }

    /// True where the body being read calls `channel`.
    fn calls_channel(&self, channel: Id) -> bool {
        // SVC-48 needs only membership. Composed sites are checked
        // separately by channel_sites (SVC-13).
        self.called_channels
            .get_or_init(|| {
                #[cfg(test)]
                CHANNEL_SCANS.update(|count| count + 1);
                let owner = self.env.declaration.typing_owner();
                let body = self.env.tree().owner(owner);
                called(self.env.program, self.env.module, (owner, body))
                    .into_iter()
                    .map(|(id, _)| id)
                    .collect()
            })
            .contains(&channel)
    }
}
