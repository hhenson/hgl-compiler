//! A slice of a fixed-size list, `xs[:2]`, that is an argument, or that gives
//! one its value: which `list<T, M>` it is, if any, is its place's to say
//! (EXPR-35), and that is not known where the argument is read first (GEN-2,
//! GEN-5). Part of the typing pass ([`super`]): [`super::operators`],
//! [`super::symbols`] and [`super::inference`] ask it of an argument, and
//! [`super::slices`] reads each slice, now and in its place.

use crate::values::call_terms::GivenTerms;
use crate::values::operands::SourceOperands;
use hgl_diagnostics::Location;

use super::candidates::typed_by_place;
use super::fit::unsized_list;
use super::typer::Placeless;
use super::{SourceUse, Typer, Written};
use crate::body::terms::{CollectionMode, CoreName, Role, Term};
use crate::hir::{Expr, ExprKind};
use crate::program_tables::{Given, Key};
use crate::types::{Signature, Type};

/// The slices that may give an expression its value.
#[derive(Default)]
struct Ends {
    slices: Vec<Location>,
    /// Whether one of them is a part of the value, and not the whole of it.
    parts: bool,
}

impl<'a> Typer<'a> {
    /// EXPR-35, GEN-5: the operand `key` of a call where `node` waits for its
    /// place ([`Self::sliced_value`]), which is read once a candidate gives it
    /// one. `None` for any other.
    pub(super) fn sliced_operand(&mut self, key: &Key, node: &SourceUse) -> Option<Given> {
        let value = self.sliced_value(node, &Type::Unknown, true)?;
        Some(Given {
            key: key.clone(),
            by_place: true,
            retried: true,
            ..Given::read(0, node.clone(), value)
        })
    }

    /// What `node` is where nothing says its size, and it is a slice of a
    /// `list<T, N>` by constants, or one of the values it may have is: an `if`
    /// or a block (CTRL-10); or a part of one is: an entry of a literal
    /// (EXPR-8, EXPR-9) or of a loop form (EXPR-17), or what `ok` or `err`
    /// takes (ERR-2). Such a slice is a `list<T>` but where its place expects
    /// a `list<T, M>`. Beside a list of a size a branch has no one type but
    /// its place's, which each is held to there, and is not known here.
    ///
    /// It is read to learn this as `shape`, what is known of its place: that
    /// brackets are a dictionary, or nothing (EXPR-9). That reading is taken
    /// back but, with `keep_flow`, for what it assigns, which a later operand
    /// may read (EXPR-3).
    pub(super) fn sliced_value(
        &mut self,
        node: &SourceUse,
        shape: &Type,
        keep_flow: bool,
    ) -> Option<Expr> {
        let mut ends = Ends::default();
        self.add_slice(node, &mut ends);
        if ends.slices.is_empty() {
            return None;
        }
        // A literal is its place's to type whatever its entries are, and its
        // first reading stands as any literal's does.
        let literal = ends.parts && typed_by_place(node);
        for typed in [true, false] {
            if !self.may_reread() {
                return None;
            }
            let mark = self.mark();
            let outer = self.placeless.replace(Placeless {
                slices: ends.slices.clone(),
                typed,
                met: false,
            });
            let value = self.read_source(node, Some(shape));
            let read = std::mem::replace(&mut self.placeless, outer);
            let met = read.is_some_and(|read| read.met);
            let stands = (met || literal)
                && self.results.diagnostics.len() == mark.results.diagnostics
                && (!typed || ends.parts || unsized_list(&value.ty));
            self.take_back(mark, stands && keep_flow);
            if stands && ends.parts {
                return Some(value);
            }
            if stands {
                let ty = if typed { value.ty } else { Type::Unknown };
                return Some(Expr::unsettled(ExprKind::Unread, ty, node.at()));
            }
            if !met {
                return None;
            }
        }
        None
    }

    /// The signature of core's `slice` where `node` calls it by its name.
    fn named_slice(&self, node: &SourceUse) -> Option<&'a Signature> {
        let callee = node.ungrouped().callee()?;
        if !callee.is_name() || self.source_local(&callee).is_some() {
            return None;
        }
        self.projection_operator(CoreName::Slice, self.named_declarations(&callee)?)
    }

    /// Adds to `found` where `node` is a slice, or where each is that the
    /// value of `node` can be or can have as a part.
    fn add_slice(&self, node: &SourceUse, found: &mut Ends) {
        let node = &node.ungrouped();
        let written = node.view();
        if written.slices() || self.named_slice(node).is_some() {
            if !self.slices_a_pack(written) {
                found.slices.push(node.at());
            }
            return;
        }
        let before = found.slices.len();
        let mut has_parts = true;
        if written.aggregate().is_some() {
            // A spread gives the entries of its list, and not the list.
            let entries = written.inputs().iter();
            for entry in entries.filter(|entry| entry.role != Role::Spread) {
                self.add_end(written.child_use(entry.value), found);
            }
        } else if let Some((_, payload)) = written.tagged_payload() {
            self.add_end(Some(payload), found);
        } else {
            has_parts = matches!(
                written.term(),
                Term::Iterate {
                    collect: CollectionMode::List,
                    ..
                }
            );
            for value in written.contextual_values() {
                self.add_end(Some(value), found);
            }
        }
        found.parts |= has_parts && found.slices.len() > before;
    }

    /// [`Self::add_slice`] of a part of what is written.
    fn add_end(&self, end: Option<Written<'_>>, found: &mut Ends) {
        if let Some(end) = end {
            self.add_slice(&end.retain(), found);
        }
    }
}
