//! The run's store in a graph (FN-9, CAP-6): what a graph puts there and reads of it as it
//! is built. Part of the writer of graphs.
//!
//! ```text
//! put(global_state, "base", 100)    evaluated where it stands, on `wiring.global_state()`
//! let base = get<i64>(..)           a Rust `let`, which the calls after it take
//! scaled(x, get<i64>(..))           a `let` before the call
//! ```
//!
//! A failure ends the construction at its own place (ERR-17).

use hgl_diagnostics::Location;
use hgl_lower::capabilities::Stored;
use hgl_lower::code::Value;
use hgl_lower::nodes::Local;
use hgl_lower::statement::Evaluate;
use hgl_lower::wire::Operand;

use super::{Writer, indent};

impl Writer<'_> {
    /// An ordinary statement of a graph at `at`. Only one that uses the store is written.
    pub(super) fn evaluated(&mut self, evaluate: &Evaluate, at: Location, depth: usize) -> String {
        let pad = indent(depth);
        match evaluate.stored(self.lowered, &self.bindings) {
            Some(Stored::Injected) => String::new(),
            Some(Stored::Effect(locals, value)) => {
                format!("{pad}let _ = {};\n", self.computed(&locals, &value))
            }
            Some(Stored::Bound(local, locals, value)) => {
                let ty = self.types[local].clone();
                let ty = self.scalar(&ty, at);
                let value = self.computed(&locals, &value);
                format!("{pad}let {}: {ty} = {value};\n", self.locals[local])
            }
            None => {
                self.decline(at, "an ordinary statement in a graph");
                String::new()
            }
        }
    }

    /// The ordinary argument `from` of a call, where it uses the store. `None` for any other.
    pub(super) fn stored_argument(&mut self, from: &Operand) -> Option<String> {
        let Operand::Value { value, .. } = from else {
            return None;
        };
        let (locals, value) = value.stored(self.lowered, &self.bindings)?;
        Some(self.computed(&locals, &value))
    }

    /// The value of ordinary code, or the end of the construction where it fails. What reads
    /// the store has ended before the failure is noted in the wiring.
    fn computed(&mut self, locals: &[Local], value: &Value) -> String {
        let scope = (self.module, locals);
        let piece = crate::nodes::in_graph(self.lowered, self.names, scope, value, 2);
        let value = self.piece.expression(piece);
        format!(
            "{{ let made = (|| -> ::std::result::Result<_, ::hgl_engine::Fault> {{ Ok({value}) }})(); \
             match made {{ Ok(value) => value, Err(fault) => {{ wiring.fail(fault); {} }} }} }}",
            self.abort
        )
    }
}
