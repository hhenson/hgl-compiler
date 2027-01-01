//! What an adaptor serves, as an instance of it does (SVC-3b, SVC-35).
//!
//! ```text
//! adaptor + its generic arguments --[served_instances]--> the interfaces
//!                                    it serves, each with its arguments
//! native adaptor                  --[adaptor_channel]--> the types of the
//!                                    channel it serves
//! interface + its generic arguments --[adaptor_arguments]--> the
//!                                    adaptor's own
//! two sets of generic arguments   --[arguments_may_be_one]--> whether
//!                                    they may be one instance
//! ```
//!
//! Admission, which `hgl_lower` does for each run, asks both: the first of
//! a binding that gives its arguments, and the second of one that leaves
//! them to each use. The analyser settles what a `serves` writes; this
//! module only reads it.

use crate::channel_sites::ChannelSiteChecks;
use crate::const_inputs::ConstInputs;
use crate::declared::MemberTypes;
use crate::values::InstanceRequests;
use crate::values::instance_walk::check_bind_instances;
use easy_ext::ext;
use hgl_diagnostics::{Diagnostics, Location, Severity};

use crate::declared::{lone_parameter, placed};
use crate::hir::{Bind, Callee, Expr, ExprKind, Stmt, TypePackArgument};
use crate::instance_set::{InstanceInputs, InstanceState, bounded_instance_key};
use crate::program::{DeclarationKind, InterfaceKind, Program};
use crate::services::{kind_of, sent, signature_of};
use crate::types::{Argument, Type};
use crate::values::{ServedArguments, applied_bind, interface_signature, types_may_meet};

/// An interface with its generic arguments, as an adaptor serves it.
#[derive(Debug, Clone, PartialEq)]
pub struct ServedInstance {
    /// The interface: its module and its declaration there.
    pub interface: (usize, usize),
    /// One for each generic parameter of the interface, as a call has
    /// them ([`crate::hir::Callee::Function`]).
    pub generics: Vec<Argument>,
    /// The types of its type pack, as a call has them.
    pub type_packs: Vec<TypePackArgument>,
}

/// The two types of the channel a native adaptor serves, with the generic
/// arguments its `serves` writes in place: what "the typed interface the
/// target code implements is derived from" (SVC-30 item 5).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdaptorChannel {
    /// The type of the channel's parameter: what a call sends.
    pub sent: Option<Type>,
    /// The channel's result type: what arrives is a delta of it.
    pub result: Option<Type>,
}

/// The channel that native adaptor `declaration` of `module` serves. `None`
/// for any other declaration, and where what it serves is no channel, which
/// has been reported.
pub fn adaptor_channel(
    program: &Program,
    module: usize,
    declaration: usize,
) -> Option<AdaptorChannel> {
    let adaptor = program.modules[module].declarations.get(declaration)?;
    if adaptor.kind != DeclarationKind::NativeAdaptor {
        return None;
    }
    // With no arguments given, a generic adaptor's own parameters stay in place.
    let served = program.served_instances((module, declaration), &[]);
    let ServedInstance {
        interface,
        generics,
        type_packs,
    } = served.first()?;
    if kind_of(program, *interface) != Some(InterfaceKind::Channel) {
        return None;
    }
    let signature = interface_signature(program, *interface, generics, type_packs)?;
    Some(AdaptorChannel {
        sent: sent(&signature).map(|parameter| parameter.ty.clone()),
        result: signature.result,
    })
}

/// The instances that serve an adaptor's callers.
#[ext(ServiceInstances)]
impl Program {
    /// True where two sets of generic arguments of one interface that are
    /// not written alike may still be one (SVC-3b item 2): a constant whose
    /// value the compiler does not work out (UNIT-13), `N` of `const N: i64 =
    /// two(true)`, may be the `2` beside it, or another such constant.
    pub fn arguments_may_be_one(
        &self,
        (left, left_packs): (&[Argument], &[TypePackArgument]),
        (right, right_packs): (&[Argument], &[TypePackArgument]),
    ) -> bool {
        let meet =
            |left: &Type, right: &Type| types_may_meet(left, right, &|at| self.is_type_pack(at));
        let one = |(left, right): (&Argument, &Argument)| match (left, right) {
            (Argument::Type(left), Argument::Type(right)) => meet(left, right),
            (Argument::Constant(left), Argument::Constant(right)) => {
                left.value.same(&right.value) != Some(false)
            }
            (Argument::NoResult, Argument::NoResult) => true,
            _ => false,
        };
        let packs = |(left, right): (&TypePackArgument, &TypePackArgument)| {
            left.types.len() == right.types.len()
                && left.types.iter().zip(&right.types).all(|(l, r)| meet(l, r))
        };
        left.len() == right.len()
            && left.iter().zip(right).all(one)
            && left_packs.len() == right_packs.len()
            && left_packs.iter().zip(right_packs).all(packs)
    }

    /// Each interface `adaptor` serves, in the order its `serves` names
    /// them, where `generics` are the adaptor's own generic arguments.
    pub fn served_instances(
        &self,
        adaptor: (usize, usize),
        generics: &[Argument],
    ) -> Vec<ServedInstance> {
        let Some(signature) = signature_of(self, adaptor) else {
            return Vec::new();
        };
        let map: Vec<(Location, &Argument)> = signature
            .generics
            .iter()
            .map(|generic| generic.at)
            .zip(generics)
            .collect();
        let served = self.modules[adaptor.0].served.get(adaptor.1);
        served
            .into_iter()
            .flatten()
            .filter_map(|served| {
                let interface = served.interface?;
                let mut served = served.clone();
                for (_, argument) in &mut served.arguments {
                    *argument = placed(argument, &map);
                }
                let given = ServedArguments::of(self, &served, signature_of(self, interface)?)?;
                Some(ServedInstance {
                    interface,
                    generics: given.generics,
                    type_packs: given.type_packs,
                })
            })
            .collect()
    }

    /// The generic arguments of `adaptor` that serve `interface` with the
    /// arguments `given`: "the adaptor's parameters and the interface's
    /// pair off, one for one" (SVC-35). `None` where it does not serve it.
    pub fn adaptor_arguments(
        &self,
        adaptor: (usize, usize),
        interface: (usize, usize),
        given: &[Argument],
    ) -> Option<Vec<Argument>> {
        let served = self.modules[adaptor.0]
            .served
            .get(adaptor.1)?
            .iter()
            .find(|served| served.interface == Some(interface))?;
        let generics = &signature_of(self, adaptor)?.generics;
        generics
            .iter()
            .map(|generic| {
                let place = served
                    .arguments
                    .iter()
                    .position(|(_, argument)| lone_parameter(argument) == Some(generic.at))?;
                given.get(place).cloned()
            })
            .collect()
    }

    /// True where the generic arguments `generics` of `id` are within what
    /// is followed of a declaration whose instances may never end: how
    /// long they are written out, and how deep their types are (GEN-13).
    pub fn follows_arguments(&self, id: (usize, usize), generics: &[Argument]) -> bool {
        bounded_instance_key(id, generics, &[], &[]).is_some()
    }

    /// How a report names the instance of the generic declaration `id` for
    /// `generics` and `type_packs`: `latest<f64>`.
    pub fn instance_text(
        &self,
        id: (usize, usize),
        generics: &[Argument],
        type_packs: &[TypePackArgument],
    ) -> String {
        crate::values::instance_name(self, id, generics, type_packs)
    }

    /// The `bind` at `position` of the binds of `module`, which leaves its
    /// adaptor's generic arguments out, with `generics` in place (SVC-3b
    /// item 5). `None` where the adaptor does not admit them, which is
    /// reported at the `bind` (SVC-35, SVC-3b item 8).
    pub fn applied_bind(
        &self,
        module: usize,
        position: usize,
        generics: &[Argument],
        diagnostics: &mut Diagnostics,
    ) -> Option<Bind> {
        let body = applied_bind(self, module, position, generics, diagnostics)?;
        body.statements
            .into_iter()
            .find_map(|statement| match statement {
                Stmt::Bind(bind) => Some(*bind),
                _ => None,
            })
    }

    /// Checks `GEN-7` body obligations for a batch of applied adaptor calls
    /// (SVC-35, GEN-7).
    pub fn check_adaptor_instances(&self, calls: &[&Expr], diagnostics: &mut Diagnostics) {
        check_bind_instances(self, calls, diagnostics);
    }

    /// Checks the body of an adaptor instantiation that `bind` makes
    /// (SVC-35, GEN-7, SVC-13): `GEN-7` body rejection when `check_gen7` is
    /// true, and channel call sites on the placed body.
    pub fn check_adaptor_instance(
        &self,
        bind: &Bind,
        check_gen7: bool,
        diagnostics: &mut Diagnostics,
    ) {
        if check_gen7 {
            // A sink of its own says whether this check reports anything: the
            // caller's does not grow by a report that it has already (ERR-9).
            let mut reports = Diagnostics::new();
            check_bind_instances(self, &[&bind.call], &mut reports);
            let accepted = reports.is_empty();
            diagnostics.absorb(reports);
            if !accepted {
                return;
            }
        }
        let ExprKind::Call {
            callee, arguments, ..
        } = &bind.call.kind
        else {
            return;
        };
        if callee.declaration() != Some(bind.adaptor) {
            return;
        }
        let requirements = match callee {
            Callee::Function { requirements, .. } | Callee::Candidate { requirements, .. } => {
                requirements.as_slice()
            }
            _ => &[],
        };
        let constants = self
            .call_const_inputs(callee, arguments)
            .unwrap_or_default();
        let inputs = InstanceInputs {
            type_packs: callee.type_packs(),
            constants: &constants,
            test_candidates: callee.test_candidates(),
            ..InstanceInputs::default()
        };
        let Some(id) = self.make_instance(bind.adaptor, callee.generics(), requirements, inputs)
        else {
            return;
        };
        let instance = self.instance(id);
        if check_gen7 && instance.state() == InstanceState::Rejected {
            for report in instance.reports() {
                if report.severity == Severity::Error {
                    let mut here = report
                        .clone()
                        .with_related(report.primary, "the instance's body rejects here");
                    here.primary = bind.call.at;
                    diagnostics.emit(here);
                }
            }
            return;
        }
        self.check_channel_sites(bind.adaptor, instance.body(), diagnostics);
    }
}
