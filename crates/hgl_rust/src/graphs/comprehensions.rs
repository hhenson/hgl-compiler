//! Writes a list comprehension over a range in a graph (EXPR-17). Part of the hgl-rust
//! transpiler.
//!
//! ```text
//! [for i in 0..<2: f(xs[i])]
//!     --[Writer]--> let mut passes_0 = ::std::vec::Vec::new();
//!                   for i in 0_i64..2 {
//!                       let temp0 = crate::f(wiring, ..);
//!                       passes_0.push(temp0);
//!                   }
//!                   let temp1 = &*stored(|| collected::<_, 2>(passes_0));
//! ```
//!
//! It is wiring and no node: each pass wires its part in the graph around it, in order, and
//! a pass that fails leaves that graph (ERR-17).

use std::fmt::Write as _;

use hgl_analyser::Type;
use hgl_lower::each::{Each, Entry};
use hgl_lower::selection::Output;
use hgl_lower::statement::Ordinary;

use super::{Writer, indent};
use crate::composites::{PATH, Shape};
use crate::names;

impl Writer<'_> {
    /// EXPR-17: the passes of `each`, whose name is the local `name`, and the list of what
    /// each of them gives.
    pub(super) fn comprehension(
        &mut self,
        each: &Each,
        (lower, upper): (&Ordinary, &Ordinary),
        name: usize,
        entry: &Entry,
        depth: usize,
    ) -> String {
        let length = match &entry.gives {
            Output::Value { ty, .. } => match (Shape::of(self.lowered.program, ty), ty) {
                (Some(Shape::List(_, length)), Type::List { element, .. }) => Ok((length, element)),
                _ => Err(ty.clone()),
            },
            _ => Err(Type::Unknown),
        };
        let (length, element) = match length {
            Ok(found) => found,
            Err(ty) => {
                self.decline(each.at, format!("a list comprehension of the type `{ty}`"));
                return String::new();
            }
        };
        let (lower, upper) = self.bounds(lower, upper);
        let name = self.locals[name].clone();
        let entries = names::passes(self.node_count);
        self.node_count += 1;
        // Each pass numbers its temporaries from zero (CTRL-7).
        self.borrowed_temps.clear();
        let mut pass = self.statements(&each.pass, depth + 1, false);
        let given = self.operand(&entry.from, each.at);
        // TYPE-5: a struct is its wires in a list.
        let given = self.wires_of(given, element, each.at);
        pass.push_str(&self.noted(depth + 1));
        let tab = indent(depth);
        let mut text = format!("{tab}let mut {entries} = ::std::vec::Vec::new();\n");
        let _ = write!(
            text,
            "{tab}for {name} in {lower}..{upper} {{\n{pass}{tab}    {entries}.push({given});\n{tab}}}\n"
        );
        let made = format!("&*{PATH}::stored(|| {PATH}::collected::<_, {length}>({entries}))");
        text.push_str(&self.placed(Some(&entry.gives), false, &made, depth, false));
        text
    }
}
