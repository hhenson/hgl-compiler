//! The loops of a graph: a `for` over a range, an ordinary collection or the connections of
//! a fixed list, and a `while` (CTRL-7, CTRL-12, CTRL-15). Part of the hgl-rust transpiler.
//!
//! ```text
//! for k in 0..<n         for k in 0_i64..n { .. }
//! for x in [1, 2]        for x in { .. vec } { .. }             each has its own snapshot
//! for name, n in book    for (name, n) in { .. vec } { .. }
//! for x in xs            for x in stored(|| *xs).iter().copied() { .. }
//! while n < 3            while { .. } { .. }
//! ```
//!
//! Each pass wires in the graph around it, as that is built, and can give its locals a new
//! value for the next one.

use std::fmt::Write as _;

use hgl_analyser::Type;
use hgl_lower::each::{Each, Over};
use hgl_lower::simple::Simple;
use hgl_lower::statement::{Ordinary, Statement};
use hgl_lower::wire::{Operand, Unwritten};

use super::branches::stored;
use super::ordinary::{BOOL, INT};
use super::{Writer, indent};

impl Writer<'_> {
    /// CTRL-7, CTRL-15. The loop `each`. `ends` is true where it ends the body of a
    /// function that gives a value (FN-3, CTRL-5): a trailing `;` then keeps Rust from
    /// taking the loop's `()` as the result.
    pub(super) fn each(&mut self, each: &Each, depth: usize, ends: bool) -> String {
        let what = match (&each.over, each.names.as_slice(), &each.entry) {
            // EXPR-17: a comprehension collects connections even over a range.
            (Over::Range { lower, upper }, [name], Some(entry)) => {
                return self.comprehension(each, (lower, upper), *name, entry, depth);
            }
            (_, _, Some(_)) => "a list comprehension over a collection in a graph",
            (Over::While(condition), _, _) => {
                return self.repeated(condition, &each.pass, depth, ends);
            }
            (Over::Positions { list, count }, [name], _) => {
                return self.positions(each, (list, *count), *name, depth, ends);
            }
            (Over::Values(values), names, _) => {
                return self.values(values, names, &each.pass, depth, ends);
            }
            (Over::Range { lower, upper }, [name], _) => {
                let (lower, upper) = self.bounds(lower, upper);
                let head = format!("for {} in {lower}..{upper}", self.locals[*name]);
                return self.passes(&head, "", &each.pass, depth, ends);
            }
            (Over::Positions { .. } | Over::Children { .. }, _, _) => {
                "a `for` loop over a list connection without a single binding"
            }
            (Over::Range { .. }, _, _) => "a range `for` loop without a single binding",
        };
        self.decline(each.at, what);
        String::new()
    }

    /// The Rust of the two ends of a range (EXPR-16), evaluated once, in this order.
    pub(super) fn bounds(&mut self, lower: &Ordinary, upper: &Ordinary) -> (String, String) {
        let mut bound = |bound: &Ordinary| match self.worked(bound, Some(&INT)) {
            // Rust takes a bare block after `..` for the loop's own.
            Some(worked) => format!("({worked})"),
            None => self.value(bound.simple(), bound.value.at),
        };
        let (mut first, last) = (bound(lower), bound(upper));
        // Two literals alone would be of Rust's `i32`.
        if let Some(Simple::Int(_)) = lower.simple() {
            first.push_str("_i64");
        }
        (first, last)
    }

    /// A Rust loop that begins with `head`, whose `pass` comes after the lines `first`.
    fn passes(
        &mut self,
        head: &str,
        first: &str,
        pass: &[Statement],
        depth: usize,
        ends: bool,
    ) -> String {
        let pass = self.statements(pass, depth + 1, false);
        let tab = indent(depth);
        let end = if ends { ";" } else { "" };
        format!("{tab}{head} {{\n{first}{pass}{tab}}}{end}\n")
    }

    /// CTRL-15, CTRL-17. The loop over the ordinary list, set or dictionary `values`, which
    /// is evaluated once: a pass that changes it changes no later one.
    fn values(
        &mut self,
        values: &Ordinary,
        names: &[usize],
        pass: &[Statement],
        depth: usize,
        ends: bool,
    ) -> String {
        let (ty, at) = (&values.value.ty, values.value.at);
        let names = match (ty, names) {
            (Type::List { .. } | Type::Set(_), [name]) => self.locals[*name].clone(),
            (Type::Dict { .. }, [key, value]) => {
                format!("({}, {})", self.locals[*key], self.locals[*value])
            }
            _ => {
                self.decline(
                    at,
                    format!("a `for` loop over an ordinary `{ty}` in a graph"),
                );
                return String::new();
            }
        };
        let from = match self.worked(values, None) {
            Some(worked) => worked,
            None => self.value(values.simple(), at),
        };
        self.passes(&format!("for {names} in {from}"), "", pass, depth, ends)
    }

    /// CTRL-12. `while`, whose condition is evaluated before each pass. Like hgraph, it has no
    /// limit of its own.
    fn repeated(
        &mut self,
        condition: &Ordinary,
        pass: &[Statement],
        depth: usize,
        ends: bool,
    ) -> String {
        let head = match (self.worked(condition, Some(&BOOL)), condition.simple()) {
            (Some(worked), _) => format!("while {worked}"),
            // Rust warns of a `while true`.
            (None, Some(Simple::Bool(true))) => "loop".to_owned(),
            (None, simple) => format!("while {}", self.value(simple, condition.value.at)),
        };
        self.passes(&head, "", pass, depth, ends)
    }

    /// CTRL-7, CTRL-15. A pass for each of the `count` connections of the fixed list `list`.
    /// They are taken before the first pass, which can give the list's name another one.
    fn positions(
        &mut self,
        each: &Each,
        (list, count): (&Result<Operand, Unwritten>, u64),
        name: usize,
        depth: usize,
        ends: bool,
    ) -> String {
        let list = match list {
            Ok(list) => list,
            Err(unwritten) => {
                self.refuse(unwritten);
                return String::new();
            }
        };
        if count == 0 {
            return String::new();
        }
        let from = self.operand(list, each.at);
        // TIME-2. What a branch reads of the graph around it is said first.
        let mut text = self.noted(depth);
        let tab = indent(depth + 1);
        let (ty, local) = (self.types[name].clone(), self.locals[name].clone());
        let mut first = String::new();
        // TYPE-5. A struct is its wires in a list, and a tuple or a list has a box here.
        let whole = self.joined(&local, &ty, each.at);
        if whole != local {
            let _ = writeln!(first, "{tab}let {local} = {whole};");
        }
        if self.boxed.contains(&name) {
            let _ = writeln!(first, "{tab}let {local} = {};", stored(&local));
        }
        let head = format!("for {local} in {}.iter().copied()", stored(&from));
        text.push_str(&self.passes(&head, &first, &each.pass, depth, ends));
        text
    }
}
