//! FN-3, FN-6: equal calls in one graph share the first call's output.
//! The transpiler supplies the native table row (including the policy) and
//! the parameter bound as configuration. Wiring knows the actual values and
//! endpoints, even across graph calls and passes of a loop.

use std::any::TypeId;
use std::collections::HashMap;

use hgl_value_rules::compare::CmpResult;
use hgl_value_rules::temporal::{CivilDateTime, Date, DateTime, Duration, Time};

use super::{Inputs, NodeId, Piece, Wire, Wiring};
use crate::types::Member;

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

/// The [`Scalar::bits`] of a value of the type.
macro_rules! bits {
    ((), $value:expr) => {
        0
    };
    (bool, $value:expr) => {
        u64::from(*$value)
    };
    (i64, $value:expr) => {
        *$value as u64
    };
    // FN-3: the sign of zero counts, the sign and payload of a NaN do not.
    (f64, $value:expr) => {
        if $value.is_nan() {
            f64::NAN.to_bits()
        } else {
            $value.to_bits()
        }
    };
    (CmpResult, $value:expr) => {
        $value.number().cast_unsigned()
    };
    // TYPE-7. Its place. The function that takes it says of which enum it is.
    (Member, $value:expr) => {
        u64::from($value.index())
    };
    (Date, $value:expr) => {
        i64::from($value.days()).cast_unsigned()
    };
    ($time:tt, $value:expr) => {
        $value.micros().cast_unsigned()
    };
}

/// Writes [`Scalar`] for each `setting` of `roles!`.
macro_rules! role {
    ($ty:tt setting) => {
        impl Scalar for $ty {
            fn bits(&self) -> u64 {
                bits!($ty, self)
            }
        }
    };
    ($ty:tt $other:ident) => {};
}
crate::roles!(role);

impl Wiring {
    /// FN-3, FN-6. A lifted function shares by concrete name, binding shape,
    /// endpoints and settings. Keep text in the key so hash collisions are harmless.
    pub fn value_call<P: Piece, K: Eq + std::hash::Hash + 'static, const I: usize>(
        &mut self,
        function: &'static str,
        consts: P::Consts,
        inputs: <P::In as Inputs>::Wires,
        endpoints: [NodeId; I],
        settings: K,
    ) -> Wire<P::Out>
    where
        P::In: 'static,
    {
        type Calls<K, const I: usize> = HashMap<(&'static str, [u32; I], K), u32>;
        let key = (
            function,
            endpoints.map(|node| node.of(self.layout.id())),
            settings,
        );
        let kind = TypeId::of::<(Calls<K, I>, P::In, P::Out)>();
        self.shared_call::<P, _>(kind, key, consts, inputs)
    }

    /// Wires a generated scalar node, sharing equal calls (FN-3). The
    /// generated code gives the same endpoints as `inputs` in port order,
    /// and the identity bits of every field of `consts` in parameter order.
    /// Panics if an endpoint belongs to another wiring.
    pub fn written<P: Piece, const I: usize, const C: usize>(
        &mut self,
        consts: P::Consts,
        inputs: <P::In as Inputs>::Wires,
        endpoints: [NodeId; I],
        settings: [u64; C],
    ) -> Wire<P::Out> {
        let key = (endpoints.map(|node| node.of(self.layout.id())), settings);
        let kind = TypeId::of::<(P, [u32; I], [u64; C])>();
        self.shared_call::<P, _>(kind, key, consts, inputs)
    }

    /// FN-3. Reuse the first node, including the site reported by a fault.
    fn shared_call<P: Piece, K: Eq + std::hash::Hash + 'static>(
        &mut self,
        kind: TypeId,
        key: K,
        consts: P::Consts,
        inputs: <P::In as Inputs>::Wires,
    ) -> Wire<P::Out> {
        self.shared(kind, key, |wiring| wiring.node::<P>(consts, inputs))
    }

    /// FN-3. The node that the first call of `key` among those of `kind` wired, which is
    /// what `wire` adds where there is none yet. A `kind` has keys of one type, and nodes
    /// that give a `T`.
    pub(super) fn shared<K: Eq + std::hash::Hash + 'static, T>(
        &mut self,
        kind: TypeId,
        key: K,
        wire: impl FnOnce(&mut Self) -> Wire<T>,
    ) -> Wire<T> {
        let calls = self
            .written
            .entry(kind)
            .or_insert_with(|| Box::new(HashMap::<K, u32>::new()));
        let calls = calls
            .downcast_ref::<HashMap<K, u32>>()
            .expect("a call table for this piece and binding shape");
        if let Some(&index) = calls.get(&key) {
            return self.wire(index);
        }
        let wire = wire(self);
        self.written
            .get_mut(&kind)
            .unwrap()
            .downcast_mut::<HashMap<K, u32>>()
            .unwrap()
            .insert(key, wire.node.index);
        wire
    }

    /// FN-3: the identity of an ordinary scalar supplied as configuration.
    pub fn setting_bits<T: Scalar>(value: T) -> u64 {
        value.bits()
    }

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
