//! What a graph wires to make text: a lifted `write` (OUT-1, DBG-1), and the inputs of a
//! lifted `format` or `debug_print` that are no scalars (FMT-6, DBG-2). Part of
//! `graphs::lifted`, which writes the piece of each.
//!
//! Such an input is read whole in each cycle, as the ordinary value that the writer of
//! value code has of its type (`nodes::repr`):
//!
//! ```text
//! set<str>         Wire<Set<Str>>    Vec<Str>
//! struct, tuple    a wire a part     Both<f64, Both<f64, ()>>, once every part is valid
//! an enum          Wire<Member>      the place of the member
//! ```

use hgl_analyser::{NamedKind, Scalar, Type};
use hgl_diagnostics::Location;
use hgl_lower::simple::{enum_member, scalar_literal};
use hgl_lower::wire::{Admits, Lifted, Operand};

use super::{MEMBER, STR, Writer, given_apart, scalar_type};
use crate::collections::Keyed;
use crate::composites::{PATH, Shape};
use crate::natives;
use crate::nodes::{self, Cycle};

/// How a piece takes an input that is no scalar.
pub(super) struct Whole {
    /// Its entry in the piece's `In`.
    pub(super) ty: String,
    /// The `let` that binds its value, where it has one.
    pub(super) guard: String,
    /// What takes the connection `default_arg_N` apart, where the input has parts.
    pub(super) apart: Option<String>,
    /// The way to each node that it reads.
    pub(super) leaves: Vec<String>,
}

impl Writer<'_> {
    /// Whether `lifted` is a call of core's that makes text of its arguments.
    pub(super) fn makes_text(&self, lifted: &Lifted) -> bool {
        let Some((module, declaration)) = lifted.call.callee.declaration() else {
            return false;
        };
        let declared = &self.lowered.program.modules[module].declarations[declaration];
        self.names.core == Some(module)
            && matches!(declared.name.as_str(), "format" | "debug_print")
    }

    /// FN-11, FN-12. The input at `slot`, of the type `ty`, read whole. `None` for a
    /// scalar and for a type that is not written.
    pub(super) fn whole_input(
        &mut self,
        ty: &Type,
        admit: &Admits,
        (slot, at): (usize, Location),
    ) -> Option<Whole> {
        if scalar_type(ty).is_some() || admit.input != *ty || admit.fallback.is_some() {
            return None;
        }
        let ordinary = nodes::ordinary_type(self.lowered.program, ty)?;
        let guard = |read: String| format!("let Some(p{slot}) = {read}");
        let whole = |ty: String, read: String| Whole {
            ty,
            guard: guard(read),
            apart: None,
            leaves: vec![String::new()],
        };
        if let Some(keyed) = Keyed::of(ty) {
            let each = match keyed {
                Keyed::Set(_) => "members",
                Keyed::Dict(..) => "entries",
            };
            let read = format!(
                "p{slot}.value().map(|held| held.{each}().collect::<::std::vec::Vec<_>>())"
            );
            return Some(whole(keyed.endpoint(), read));
        }
        if matches!(ty, Type::Named { kind, .. } if *kind == NamedKind::Enum) {
            let read = format!("p{slot}.value().map(|held| held.index() as usize)");
            return Some(whole(MEMBER.to_owned(), read));
        }
        // FN-12. A value with parts is given once each of them is valid.
        let shape = Shape::of(self.lowered.program, ty).filter(Shape::is_kept)?;
        let mut read = format!("{}::read(&p{slot})", shape.entry_parts());
        if shape.value() != ordinary {
            // A list of scalars has another form in an endpoint than in a local.
            let Shape::List(element, _) = &shape else {
                return None;
            };
            if !matches!(**element, Shape::Leaf(_)) {
                return None;
            }
            read.push_str(".map(|held| held.0.to_vec())");
        }
        let name = format!("default_arg_{slot}");
        let given = (name.as_str(), ty, at);
        let apart = given_apart(self.lowered, self.names, self.module, given);
        let apart = self.piece.expression(apart);
        Some(Whole {
            ty: format!("{PATH}::Group<{}>", shape.places()),
            guard: guard(read),
            apart: Some(apart),
            leaves: shape.leaves(),
        })
    }

    /// OUT-1, FN-6. `write` over a connection: a node that writes at each tick.
    pub(super) fn write_call(&mut self, lifted: &Lifted) -> String {
        let id = lifted.call.callee.declaration().expect("core's `write`");
        let details = &self.lowered.program.modules[id.0].details[id.1];
        let hgl_analyser::Detail::Callable(signature) = details else {
            unreachable!("a function has a callable signature");
        };
        let types: Vec<_> = signature.parameters.iter().map(|of| &of.ty).collect();
        let Some(ports) = self.ports(lifted, "write", &types) else {
            return String::new();
        };
        let [text, stream, flush] = ports.arguments.as_slice() else {
            unreachable!("the parameters of `write`");
        };
        let body = format!("{}::write(&{text}, {stream}, {flush})", nodes::OUTPUT);
        self.piece.rules = true;
        let key = format!("write:{}", ports.shape);
        self.adapt(ports, "write", &key, lifted.at, None, &body)
    }

    /// OUT-1. Whether `ty` is that of the stream in `lifted`, a call of `write`. Any other
    /// function takes the member itself.
    pub(super) fn is_stream(&self, lifted: &Lifted, ty: &Type) -> bool {
        let called = lifted.call.callee.declaration();
        let called = called.and_then(|(module, at)| self.lowered.operations.get(module, at));
        called.is_some_and(natives::is_write)
            && matches!(ty, Type::Named { module, name, kind: NamedKind::Enum, .. }
            if self.names.core == Some(*module) && name == "Stream")
    }

    /// OUT-1. Whether the stream that `operand` names is standard output.
    pub(super) fn stream_operand(&mut self, operand: &Operand, at: Location) -> String {
        let member = match operand {
            Operand::Value { value, .. } => enum_member(&value.value),
            Operand::Default { value, .. } => enum_member(&value.value),
            _ => None,
        };
        match member {
            Some(member) => (member == 0).to_string(),
            None => {
                self.decline(at, "a stream that the call does not name");
                String::new()
            }
        }
    }

    /// FN-3, FMT-3. A text that is worked out as the graph is built: the pattern of a
    /// `debug_print` with its line end, say. `None` for any other operand. It can fail and
    /// it can write a line, so the caller binds it in the order written (EXPR-2).
    pub(super) fn built_text(&mut self, operand: &Operand) -> Option<String> {
        let Operand::Value { value, .. } = operand else {
            return None;
        };
        if value.value.ty != Type::Scalar(Scalar::Str)
            || operand.simple().is_some()
            || scalar_literal(&value.value).is_some()
        {
            return None;
        }
        let (locals, value) = value.lowered(self.lowered, &self.bindings)?;
        let made = nodes::expression(
            self.lowered,
            self.names,
            self.module,
            (&locals, &value),
            Cycle::None,
        );
        let made = self.piece.expression(made);
        // ERR-17. Stop this graph where working it out fails.
        Some(format!(
            "{{ #[allow(unused_braces, unused_parens)] let made = \
             || -> ::std::result::Result<{STR}, ::hgl_engine::Fault> {{ Ok({made}) }}; \
             match made() {{ Ok(value) => value, Err(fault) => {{ wiring.fail(fault); {} }} }} }}",
            self.abort
        ))
    }
}

/// The name of `ty` in the key of a shared node: two modules can each have a struct of one
/// name.
pub(super) fn named(ty: &Type) -> String {
    match ty {
        Type::Named {
            module,
            declaration,
            ..
        } => format!("{ty}@{module}.{declaration}"),
        _ => ty.to_string(),
    }
}
