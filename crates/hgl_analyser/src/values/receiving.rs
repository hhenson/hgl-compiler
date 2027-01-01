//! What an adaptor's body writes of a channel around a plain call: the
//! receiving forms `burst` and `conflate` (SVC-16), and the status it
//! gives a channel it serves (SVC-49). Part of the typing pass
//! ([`super`]). Where a channel is called is [`super::channels`]'s.

use crate::near_names::among_unwritten;
use crate::values::operands::SourceOperands;
use hgl_diagnostics::{Category, Location};

use super::Typer;
use super::operands::SourceUse;
use crate::body::walk;
use crate::channels::STATUS;
use crate::hir::{Expr, ExprKind, ReceivingForm, Stmt};
use crate::program::InterfaceKind;
use crate::services::{core_type, kind_of, signature_of};
use crate::types::{ConstantValue, Scalar, Type};
use crate::{codes, error, local_error};

/// A channel: its module and its declaration there.
type Id = (usize, usize);

/// The option of `burst` (SVC-16 item 2).
const MAX_BURST: &str = "max_burst";

impl Typer<'_> {
    // ---- The receiving forms (SVC-16) ----

    /// `burst(wire(x))` or `conflate(wire(x))` at the call `node`; `None`
    /// where it is neither. "As the callee of a call in an adaptor's body
    /// each name is its form, whatever else binds it (LEX-10)."
    pub(super) fn receiving_form(
        &mut self,
        node: &SourceUse,
        expected: Option<&Type>,
    ) -> Option<(ExprKind, Type)> {
        if !self.in_adaptor_body(node.view()) {
            return None;
        }
        // A name with generic arguments, `burst<i64>(wire(x))`, is
        // written at the whole.
        let callee = node.callee();
        let generics = callee.is_none();
        let callee = callee.unwrap_or_else(|| node.clone());
        if callee.qualified() || !(generics || callee.is_name()) {
            return None;
        }
        let name = callee.name()?;
        let node = &if generics {
            node.construction()
        } else {
            node.clone()
        };
        let form = ReceivingForm::of(&name.text)?;
        let word = form.as_str();
        let at = Location::new(self.env.file, name.span);
        let reported = self.results.diagnostics.len();
        if generics {
            self.results.diagnostics.emit(error(
                Category::Type,
                codes::GENERIC_ARGUMENT_COUNT,
                at,
                format!("`{word}` takes no generic argument"),
                "SVC-16",
            ));
        }
        let max_burst = self.max_burst(node, form);
        let arguments = self.call_arguments(node);
        let channel = match arguments.as_slice() {
            [(None, argument)] if node.spreads().next().is_none() => self
                .called_channel(argument)
                .map(|channel| (channel, argument.clone())),
            _ => None,
        };
        let Some((channel, argument)) = channel else {
            // What stands in its place is read for what it reports.
            for (_, argument) in &arguments {
                self.expression(argument, Some(&Type::Unknown));
            }
            if self.results.diagnostics.len() == reported {
                self.receiving_fault(
                    at,
                    format!(
                        "`{word}` takes the call of a channel itself, `{word}(name(...))`, and \
                         no connection"
                    ),
                );
            }
            return Some((ExprKind::Unread, Type::Unknown));
        };
        let result = signature_of(self.env.program, channel).and_then(|read| read.result.as_ref());
        let received = expected.filter(|_| form == ReceivingForm::Conflate);
        // SVC-16 item 6. Nothing more is reported of the call (ERR-9).
        if result.is_none() {
            self.unread_call(&argument.ungrouped());
            self.receiving_fault(
                at,
                format!("this channel has no result type, and `{word}` has nothing to receive"),
            );
            return Some((ExprKind::Unread, Type::Unknown));
        }
        let call = self.expression(&argument, received);
        if self.results.diagnostics.len() != reported {
            return Some((ExprKind::Unread, Type::Unknown));
        }
        let ty = match form {
            ReceivingForm::Conflate => call.ty.clone(),
            ReceivingForm::Burst => self.burst_type(&call),
        };
        let kind = ExprKind::Receive {
            form,
            max_burst: max_burst.map(Box::new),
            call: Box::new(call),
        };
        Some((kind, ty))
    }

    /// Reports a receiving form at `at` that SVC-16 rejects.
    fn receiving_fault(&mut self, at: Location, message: String) {
        self.results.diagnostics.emit(local_error(
            Category::Type,
            codes::local::CHANNEL_RECEIVING,
            at,
            message,
            "SVC-16",
        ));
    }

    /// `atomic<list<delta<R>>>` for the call `call` of a channel with the
    /// result type R. "It admits an R that has a delta ... and one that
    /// has none rejects as `delta<R>` written does (TYPE-16)."
    fn burst_type(&mut self, call: &Expr) -> Type {
        if call.ty == Type::Unknown {
            return Type::Unknown;
        }
        if crate::type_values::holds_or_report(
            self.env.program,
            &call.ty,
            call.at,
            self.results.diagnostics,
        ) {
            self.results.diagnostics.emit(error(
                Category::Shape,
                codes::DELTA_UNSUPPORTED_SHAPE,
                call.at,
                format!(
                    "`burst` gives a list of deltas, and `{}` has no delta",
                    call.ty
                ),
                "TYPE-16",
            ));
            return Type::Unknown;
        }
        Type::atomic(Type::List {
            element: Box::new(Type::delta(call.ty.clone())),
            size: None,
        })
    }

    /// The channel `node` is a call of, if it is one's.
    fn called_channel(&self, node: &SourceUse) -> Option<Id> {
        let call = node.ungrouped();
        call.list_site()?;
        // A name with generic arguments, `batches<i64>()`, is bound where
        // the whole is written.
        let callee = call.callee().unwrap_or_else(|| call.clone());
        let (module, declarations) = self.named_declarations(&callee)?;
        declarations
            .iter()
            .map(|&declaration| (module, declaration))
            .find(|&id| kind_of(self.env.program, id) == Some(InterfaceKind::Channel))
    }

    /// Reads the options of a receiving form: `max_burst` of `burst`
    /// (SVC-16 items 2 and 3), and no other.
    fn max_burst(&mut self, node: &SourceUse, form: ReceivingForm) -> Option<Expr> {
        let mut read: Option<(Expr, Location)> = None;
        let options: Vec<_> = node.configuration().collect();
        for (option, value) in options {
            let at = Location::new(self.env.file, option.span);
            let known = form == ReceivingForm::Burst && option.text.as_ref() == MAX_BURST;
            let first = read.as_ref().map(|(_, first)| *first);
            if !known {
                let names = (form == ReceivingForm::Burst).then_some(MAX_BURST);
                let of = format!("`{}`", form.as_str());
                let call = (node.owner, node.used);
                self.results.diagnostics.emit(
                    error(
                        Category::Name,
                        codes::ARGUMENT_UNKNOWN,
                        at,
                        format!("`{}` has no option `{}`", form.as_str(), option.text),
                        "SVC-16",
                    )
                    .seeking(&option.text, among_unwritten(of, "an option", names, call)),
                );
            } else if let Some(first) = first {
                self.results.diagnostics.emit(
                    error(
                        Category::Name,
                        codes::ARGUMENT_DUPLICATE,
                        at,
                        format!("the option `{MAX_BURST}` is given twice"),
                        "EXPR-2",
                    )
                    .with_related(first, "first given here"),
                );
            }
            if !known || first.is_some() {
                self.expression(&value, Some(&Type::Unknown));
                continue;
            }
            let limit = self.max_burst_value(&value);
            read = Some((limit, at));
        }
        read.map(|(limit, _)| limit)
    }

    /// The `max_burst` written at `node`: "an `i64` more than zero", and
    /// "a constant expression as a hook's is (FN-1), which may also read
    /// the adaptor's options".
    fn max_burst_value(&mut self, node: &SourceUse) -> Expr {
        let count = Type::Scalar(Scalar::I64);
        let reported = self.results.diagnostics.len();
        let value = self.expression(node, Some(&count));
        let value = self.fit(value, &count, &format!("the option `{MAX_BURST}`"));
        if self.results.diagnostics.len() != reported || matches!(value.kind, ExprKind::Unread) {
            return value;
        }
        // An adaptor's options are its first locals, and each is fixed
        // when the adaptor is bound.
        let options: Vec<usize> = (0..self.env.signature.parameters.len()).collect();
        if !self.is_fixed(&value, &options) {
            self.receiving_fault(
                node.at(),
                format!(
                    "`{MAX_BURST}` is known before the graph is built: a constant expression, \
                     which may read the adaptor's options, and this is none"
                ),
            );
        } else if let Ok(read) = self.source_constant(node, Some(&count)) {
            if matches!(read, ConstantValue::Int(limit) if limit <= 0) {
                self.receiving_fault(node.at(), format!("`{MAX_BURST}` is more than zero"));
            } else {
                // GEN-7l: one that a generic argument decides is judged
                // in the instance.
                self.defer_value_check(&read, node.view());
            }
        }
        value
    }

    // ---- The status of a served channel (SVC-49) ----

    /// `wire.status = link` for a channel this adaptor serves: a
    /// connection of `result<channel_status, error>` (item 3). `None` for
    /// any other place, an interface's among them, which
    /// [`crate::services::check`] reports; so it does where the statement
    /// stands and how often.
    pub(super) fn status_assignment(
        &mut self,
        node: &SourceUse,
        place: &SourceUse,
        value: &SourceUse,
    ) -> Option<Stmt> {
        let base = place.operand(crate::body::terms::Operand::Base)?;
        let interface = self.interface_named(base.view())?;
        // The member's name is the last token: any word (LEX-9).
        let member = walk::tokens(place.body(), place.used).last()?;
        if kind_of(self.env.program, interface) != Some(InterfaceKind::Channel)
            || member.text.as_ref() != STATUS
            || !self
                .serving()?
                .iter()
                .any(|served| served.interface == Some(interface))
        {
            return None;
        }
        let ty = Type::Result {
            value: Box::new(core_type(self.env.program, "channel_status")),
            error: Box::new(Type::Error),
        };
        let name = &self.env.program.modules[interface.0].declarations[interface.1].name;
        let value = self.expression(value, Some(&ty));
        let value = self.fit_result(value, &ty, &format!("the status of `{name}`"));
        Some(Stmt::ChannelStatus {
            interface,
            value,
            at: node.at(),
        })
    }
}
