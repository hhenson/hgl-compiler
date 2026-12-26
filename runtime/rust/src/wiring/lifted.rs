//! FN-3, FN-6: equal lifted calls in one graph share the first call's output.
//! The transpiler supplies the native table row (including the policy) and
//! the parameter bound as configuration. Wiring knows the actual values and
//! endpoints, even across graph calls and passes of a loop.

use std::any::TypeId;

use super::{Inputs, Piece, Wire, Wiring};

/// The row determines the signature. Keep its Rust types too so that even
/// a hand-written caller reusing a row cannot mix wires of different types.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(super) struct Call {
    native: (usize, &'static str),
    signature: TypeId,
    inputs: [u32; 2],
    constant: u64,
}

/// The inputs of the unary and binary natives that the transpiler lifts.
pub trait Endpoints {
    /// The node numbers in parameter order, checked against this graph.
    fn indices(&self, wiring: &Wiring) -> [u32; 2];
}

impl<T> Endpoints for (Wire<T>,) {
    fn indices(&self, wiring: &Wiring) -> [u32; 2] {
        [self.0.node.of(wiring.layout.id()), u32::MAX]
    }
}

impl<T, U> Endpoints for (Wire<T>, Wire<U>) {
    fn indices(&self, wiring: &Wiring) -> [u32; 2] {
        [
            self.0.node.of(wiring.layout.id()),
            self.1.node.of(wiring.layout.id()),
        ]
    }
}

/// FN-3: the identity of a scalar configuration value of a known type.
pub trait Scalar {
    /// The bits to compare, with a single representation for NaNs.
    fn bits(&self) -> u64;
}

impl Scalar for () {
    fn bits(&self) -> u64 {
        0
    }
}

impl Scalar for bool {
    fn bits(&self) -> u64 {
        u64::from(*self)
    }
}

impl Scalar for i64 {
    fn bits(&self) -> u64 {
        *self as u64
    }
}

impl Scalar for f64 {
    fn bits(&self) -> u64 {
        // FN-3: the sign of zero counts, the sign and payload of a NaN do not.
        if self.is_nan() {
            f64::NAN.to_bits()
        } else {
            self.to_bits()
        }
    }
}

impl Wiring {
    /// Wires a lifted scalar native of core (FN-6). `native` is its row and
    /// the name of its scalar parameter, or the empty string for none.
    /// Panics if an input is of another wiring.
    pub fn lifted<P: Piece>(
        &mut self,
        native: (usize, &'static str),
        consts: P::Consts,
        inputs: <P::In as Inputs>::Wires,
    ) -> Wire<P::Out>
    where
        P::In: 'static,
        P::Consts: Scalar,
        <P::In as Inputs>::Wires: Endpoints,
    {
        let call = Call {
            native,
            signature: TypeId::of::<(P::In, P::Consts, P::Out)>(),
            inputs: inputs.indices(self),
            constant: consts.bits(),
        };
        // ERR-17.5: keep the first Piece and its place even when only a
        // later call's result reaches the plan.
        if let Some(&index) = self.lifted.get(&call) {
            return self.wire(index);
        }
        let wire = self.node::<P>(consts, inputs);
        self.lifted.insert(call, wire.node.index);
        wire
    }
}
