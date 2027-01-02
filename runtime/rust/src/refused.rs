//! Programs that must not compile, as documentation tests. S1 to S10 are the
//! programs of `docs/design/hgl-rust/reviews/soundness.md`. Those that
//! compile are in `memory/tests.rs`, where they run or panic.
//!
//! Only a nightly compiler checks the error code of such a test, so the run
//! under Miri does. On a stable one any error passes.
//!
//! S1. A reference is not stored: it could outlive what it names.
//!
//! ```compile_fail,E0277
//! fn stored<T: hgl_engine::memory::Stored>() {}
//! stored::<&'static str>();
//! ```
//!
//! Nor does a hand-written `impl` get past `'static`.
//!
//! ```compile_fail,E0478
//! struct Held<'a>(&'a str);
//! unsafe impl<'a> hgl_engine::memory::Stored for Held<'a> {}
//! ```
//!
//! S4. No offset is made outside the engine, and no view or stamp.
//!
//! ```compile_fail,E0603
//! use hgl_engine::memory::Off;
//! ```
//!
//! ```compile_fail,E0451
//! use hgl_engine::memory::Stamped;
//! let forged = Stamped { stamp: Default::default(), value: 2.0 };
//! ```
//!
//! ```compile_fail,E0451
//! use hgl_engine::memory::{In, Stamped};
//! let place = Stamped::never(2.0);
//! let forged = In { place: Some(&place), now: 1, started: Default::default() };
//! ```
//!
//! ```compile_fail,E0624
//! use hgl_engine::memory::{Out, Stamped};
//! let mut place = Stamped::never(2.0);
//! let forged = Out::new(&mut place, 1);
//! ```
//!
//! Nor does generated code reach the other members of a `map`.
//!
//! ```compile_fail,E0603
//! use hgl_engine::memory::{Others, Slab};
//! ```
//!
//! S6. What changes through a shared reference is not stored inline.
//!
//! ```compile_fail,E0277
//! fn stored<T: hgl_engine::memory::Stored>() {}
//! stored::<std::sync::atomic::AtomicU64>();
//! ```
//!
//! ```compile_fail,E0277
//! fn stored<T: hgl_engine::memory::Stored>() {}
//! stored::<std::sync::Mutex<i64>>();
//! ```
//!
//! ```compile_fail,E0277
//! hgl_engine::stored! {
//!     struct Hidden { count: i64, cell: std::sync::OnceLock<i64> }
//! }
//! ```
//!
//! S7. What two threads may not read is not stored, by hand neither.
//!
//! ```compile_fail,E0277
//! struct Shared(std::rc::Rc<i64>);
//! unsafe impl hgl_engine::memory::Stored for Shared {}
//! ```
//!
//! Generated code forbids `unsafe`: it has `stored!`, and no `impl` by hand.
//! A lint has no error code.
//!
//! ```compile_fail
//! #![forbid(unsafe_code)]
//! struct Plain(i64);
//! unsafe impl hgl_engine::memory::Stored for Plain {}
//! ```
//!
//! The wiring. A wire of another type than the input's is refused.
//!
//! ```compile_fail,E0308
//! use hgl_engine::{Piece, Wire, Wiring};
//! fn wire<P: Piece<Consts = (), In = (i64,)>>(wiring: &mut Wiring, wire: Wire<f64>) {
//!     wiring.node::<P>((), (wire,));
//! }
//! ```
//!
//! A `map` splits dictionaries and nothing else.
//!
//! ```compile_fail,E0277
//! use hgl_engine::{Join, NodeDesc, Wire, Wiring};
//! fn wire(wiring: &mut Wiring, map: &'static NodeDesc, wire: Wire<i64>) {
//!     wiring.map(map, Join::Inner, (wire,), |inner, _| inner.key::<i64>());
//! }
//! ```
//!
//! No view outlives the evaluation that it was made for.
//!
//! ```compile_fail,E0521
//! use hgl_engine::{Cx, Fault, In, NodeDesc, Out, Piece, Place, stored};
//! use std::cell::Cell;
//! thread_local! {
//!     static KEPT: Cell<Option<In<'static, i64>>> = const { Cell::new(None) };
//! }
//! stored! { struct Keep {} }
//! impl Piece for Keep {
//!     const DESC: &'static NodeDesc =
//!         &NodeDesc { name: "keep", at: Place { file: "keep.hgl", line: 1 } };
//!     type Consts = ();
//!     type In = (i64,);
//!     type Out = ();
//!     fn init(_: &()) -> Result<Self, Fault> {
//!         Ok(Keep {})
//!     }
//!     fn run(
//!         &mut self,
//!         _: &(),
//!         (value,): (In<'_, i64>,),
//!         _: &mut Out<'_, ()>,
//!         _: &mut Cx<'_>,
//!     ) -> Result<(), Fault> {
//!         KEPT.set(Some(value));
//!         Ok(())
//!     }
//! }
//! ```
//!
//! No other type is the inputs of a node, and what the engine hears from a
//! node is its own.
//!
//! ```compile_fail,E0277
//! fn inputs<T: hgl_engine::Inputs>() {}
//! inputs::<i64>();
//! ```
//!
//! ```compile_fail,E0603
//! use hgl_engine::flow::Flow;
//! ```
