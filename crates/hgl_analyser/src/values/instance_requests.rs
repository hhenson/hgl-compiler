//! The request for an instance of a generic declaration (GEN-2, GEN-13):
//! [`Program::make_instance`] reads the declaration for one call's types
//! the first time its key is asked for, and gives the table's entry each
//! time after. Part of the typing pass ([`super`]), which asks for the
//! instances it judges (GEN-7); the monomorphisation pass asks for those a
//! target writes.
//!
//! The table and the key are [`crate::instance_set`]'s, below every reader
//! of the model, and reading the declaration is [`crate::instance`]'s, above
//! this file. Only this file joins the two, so the model does not depend on
//! the typing that fills its table.

use crate::instance::InstanceReads;
use easy_ext::ext;
use std::cell::RefCell;

use hgl_diagnostics::Diagnostics;

use crate::hir::Answer;
use crate::instance_set::{Faults, InstanceId, InstanceInputs, Request};
use crate::program::Program;
use crate::types::Argument;

/// The request for an instance, made once for its key.
#[ext(InstanceRequests)]
impl Program {
    /// The instance a request makes, made once for its key: the
    /// declaration's signature and body as the request takes them
    /// ([`crate::instance_set::Instance`]). `None` for a declaration that
    /// is no function, or has no body. Only the analyser's checks and its
    /// monomorphisation pass make instances; every later stage reads them
    /// by ID.
    ///
    /// `generics` is what each generic parameter stands for, in the
    /// order declared, and `requirements` what answers each requirement
    /// the declaration states: both as a call records them
    /// ([`crate::hir::Callee`]). `inputs` gives the functions, packs,
    /// const inputs and test scope the call supplies.
    pub(crate) fn make_instance(
        &self,
        declaration: (usize, usize),
        generics: &[Argument],
        requirements: &[Answer],
        inputs: InstanceInputs<'_>,
    ) -> Option<InstanceId> {
        let inputs = self.relevant_inputs(declaration, inputs);
        let request = Request {
            declaration,
            generics,
            requirements,
            inputs,
        };
        let key = request.key(self);
        if let Some(found) = self.asked_instance(&key) {
            return found;
        }
        // TIME-12: the making call's fixed store inputs are this
        // instance's, whichever stage asks for it first.
        let made = {
            let _store_inputs = self.store_input_scope(declaration, inputs.constants);
            let placing = RefCell::new(Diagnostics::new());
            let mut body = Diagnostics::new();
            self.checked_instance(
                declaration,
                generics,
                requirements,
                inputs,
                &placing,
                &mut body,
            )
            .map(|checked| {
                let faults = Faults {
                    placing: placing.into_inner(),
                    body,
                };
                (checked, faults)
            })
        };
        self.enter_instance(declaration, key, made)
    }
}
