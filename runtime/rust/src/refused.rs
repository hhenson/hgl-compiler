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
//! let forged = Stamped { stamp: 1, value: 2.0 };
//! ```
//!
//! ```compile_fail,E0451
//! use hgl_engine::memory::{In, Stamped};
//! let place = Stamped::never(2.0);
//! let forged = In { place: &place, now: 1 };
//! ```
//!
//! ```compile_fail,E0624
//! use hgl_engine::memory::{Out, Stamped};
//! let mut place = Stamped::never(2.0);
//! let forged = Out::new(&mut place, 1);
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
