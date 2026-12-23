//! What an adaptor serves, as an instance of it does (SVC-3b, SVC-35).
//!
//! ```text
//! adaptor + its generic arguments --[served_instances]--> the interfaces
//!                                    it serves, each with its arguments
//! interface + its generic arguments --[adaptor_arguments]--> the
//!                                    adaptor's own
//! ```
//!
//! Admission, which `hgl_lower` does for each run, asks both: the first of
//! a binding that gives its arguments, and the second of one that leaves
//! them to each use. The analyser settles what a `serves` writes; this
//! module only reads it.

use hgl_diagnostics::{Diagnostics, Location};

use crate::declared::placed;
use crate::hir::{Bind, Stmt, TypePackArgument};
use crate::instance_set::bounded_instance_key;
use crate::program::Program;
use crate::services::{lone_parameter, signature_of};
use crate::types::Argument;
use crate::values::{ServedArguments, applied_bind};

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

impl Program {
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
                let given = ServedArguments::of(&served, signature_of(self, interface)?)?;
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
}
