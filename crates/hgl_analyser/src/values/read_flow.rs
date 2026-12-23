//! Local bindings, facts and control state of a typing read. A speculative
//! read snapshots the whole value so each field participates in rollback.

use std::collections::HashMap;

use hgl_diagnostics::Location;

use super::{CapturedOutput, Fact, children::ChildOrigin, forwarded_packs::BoundPack};
use crate::{
    hir::{Local, LocalId, PackKey},
    types::{Argument, Type},
};

/// The local state a read owns. Modes and the requirement solver have separate state.
// `PartialEq` compares two readers' states: the rollback check, and the
// context a memoised reading was read in (`super::readings`).
#[derive(Clone, Default, PartialEq)]
#[cfg_attr(debug_assertions, derive(Debug))]
pub(super) struct Flow {
    /// The parameters and locals found so far.
    pub(super) locals: Vec<Local>,
    /// The local each declaration is, by where its name is declared.
    pub(super) declared: HashMap<Location, LocalId>,
    /// For each local, whether every path to here has given it a value
    /// (EXPR-3).
    pub(super) assigned: Vec<bool>,
    /// True when every path to here has returned from the function
    /// (CTRL-5).
    pub(super) returned: bool,
    /// True once a statement this pass does not read has been met: it
    /// may return, so the function is not said to end with no value.
    pub(super) unsure: bool,
    /// Inside a branch of an `if` whose condition is a connection, how
    /// many locals there were where the nearest such `if` began: a
    /// `var` before that is declared outside it (CTRL-14).
    pub(super) temporal: Option<usize>,
    /// True once a `return` with a value stands in a branch selected at
    /// runtime: the graph's result is then the continuation's where the
    /// branch is not selected, so every path returns (CTRL-14).
    pub(super) must_return: bool,
    /// For a switch or a conditional whose tail would return on every
    /// path, the switches whose enum coverage must still be proved
    /// (CTRL-6, CTRL-14).
    pub(super) returning_tails: HashMap<Location, Vec<Location>>,
    /// Inside a composition loop that makes one child for each member,
    /// how many locals there were where the outermost such loop began:
    /// a `var` before that is declared outside it (CTRL-15).
    pub(super) dynamic: Option<usize>,
    /// Names of active graph range passes with constant bounds (CTRL-16).
    pub(super) unrolled_range_bindings: Vec<LocalId>,
    /// The local that is a node's injected `out`, its result (TIME-7).
    pub(super) out: Option<LocalId>,
    /// What tests have proved where the pass is reading: a binding is
    /// not null (ERR-12), or a temporal input is valid (TIME-4). A
    /// binding that is refined is immutable, and an input's validity
    /// does not change within an evaluation, so what is proved holds to
    /// the end of the block it is proved in: the list grows as tests
    /// are met, and is cut back to where it stood when a branch or a
    /// block ends.
    pub(super) present: Vec<Fact>,
    /// Inferred bindings whose type depends on per-instance operator selection.
    pub(super) provisional_locals: HashMap<LocalId, Type>,
    /// Inferred bindings of a generic value parameter of no one known
    /// type, each with where that is declared (GEN-7d).
    pub(super) untyped_locals: HashMap<LocalId, Location>,
    /// The locals a capability has been bound to, each with the
    /// capability it is: `let bound = clock` (TIME-8: "Binding one to a
    /// `let` ... [is a use]"). The local is then the capability under
    /// another name, and is held to the same rule, whether or not core
    /// has given the capability a type.
    pub(super) aliases: HashMap<LocalId, LocalId>,
    /// Where each inferred `let` holding a child endpoint comes from
    /// (ERR-14). Known paths still require the same guards at a read.
    pub(super) bound_children: HashMap<LocalId, ChildOrigin>,
    /// The locals a capture is bound to, each with what its `.value`
    /// is (ERR-7: "What it gives is bound with `let` and read through
    /// two connections").
    pub(super) captures: HashMap<LocalId, CapturedOutput>,
    /// True once `start` has used the node's scheduler or alarm, which
    /// may then wake it (TIME-3).
    pub(super) driven: bool,
    /// Where the node writes `modified([])`, which subscribes to no
    /// input: the node's scheduler or alarm is what wakes the handler
    /// (TIME-3). The hooks may be written in any order, so each is
    /// judged when the whole node has been read.
    pub(super) undriven: Vec<Location>,
    /// Active computed-pack passes, from the outermost to the current one.
    pub(super) pack_passes: Vec<(String, PackKey)>,
    /// CTRL-16 field names in the currently expanded struct loop passes.
    pub(super) field_passes: Vec<(Location, Argument)>,
    /// The loops being read over a value of a generic struct parameter
    /// (CTRL-12, GEN-10): where each binds its field value, with the
    /// type it loops over.
    pub(super) field_items: Vec<(Location, String, Type)>,
    /// The same loops' name bindings (CTRL-15), each with the type it
    /// loops over and the type of its field value where it binds one:
    /// `getattr_(other, name)` reads the field the pass names (GEN-19).
    pub(super) field_names: Vec<(LocalId, Type, Option<Type>)>,
    /// Packs bound by `let`. Only their individual entries reach lowering.
    pub(super) bound_packs: HashMap<LocalId, BoundPack>,
    /// The generic value parameters of the declaration being read that
    /// its `requires` binds, each where it is declared with the constant
    /// it is bound to (GEN-3: "A positive conjunctive equality may bind
    /// one unresolved generic from known data"): `M` of `requires M ==
    /// .slow` is `.slow` where the body gives it to an option.
    pub(super) bound: Vec<(Location, Argument)>,
    /// The generic value parameters its `requires` says are the same
    /// constant as another or as one written, each with that one, which
    /// is what it stands for in a type (GEN-7, D1). No chain comes back.
    pub(super) equated: Vec<(Location, Argument)>,
}

impl Flow {
    /// ERR-12: the type visible at this read and whether the path proves
    /// presence. A generic graph can have that proof before it knows the type.
    pub(super) fn local_read_type(&self, local: LocalId) -> (&Type, bool) {
        let present = self.present.contains(&Fact::Present(local));
        let ty = match &self.locals[local].ty {
            Type::Nullable(inner) if present => inner.as_ref(),
            ty => ty,
        };
        (ty, present)
    }

    /// Restores the snapshot, optionally retaining assignment and return
    /// effects on the enclosing path (EXPR-5, CTRL-5, CTRL-11, TIME-8).
    pub(super) fn restore(&mut self, saved: Self, keep_flow: bool) {
        let mut read = std::mem::replace(self, saved);
        if keep_flow {
            // The retained effects can refer to locals already in scope.
            // New declarations and their aliases go with the discarded read.
            let enclosing = self.locals.len();
            read.locals.truncate(enclosing);
            read.assigned.truncate(enclosing);
            read.aliases.retain(|local, _| *local < enclosing);
            self.keep_path(read);
        }
    }

    fn keep_path(&mut self, read: Self) {
        self.locals = read.locals;
        self.assigned = read.assigned;
        self.aliases = read.aliases;
        self.returned = read.returned;
        self.unsure = read.unsure;
        self.must_return = read.must_return;
        self.returning_tails = read.returning_tails;
    }

    /// Checks the whole state, allowing only the path effects kept by restore.
    #[cfg(debug_assertions)]
    pub(super) fn check(
        &mut self,
        current: &mut Self,
        keep_flow: bool,
        changed: &mut Vec<&'static str>,
    ) {
        if keep_flow {
            let local_identity_changed = self.locals.len() != current.locals.len()
                || self
                    .locals
                    .iter()
                    .zip(&current.locals)
                    .any(|(before, after)| {
                        before.name != after.name
                            || before.at != after.at
                            || before.kind != after.kind
                            || (before.ty != after.ty
                                && format!("{:?}", before.ty) != format!("{:?}", after.ty))
                    });
            if local_identity_changed {
                changed.push("locals");
            }
            if current
                .aliases
                .keys()
                .any(|local| *local >= self.locals.len())
            {
                changed.push("aliases");
            }
            // Mask the path in both snapshots with the same rule as restore.
            self.keep_path(Self::default());
            current.keep_path(Self::default());
        }
        // HGL type equality is not reflexive for unevaluated constants.
        if self != current && format!("{self:?}") != format!("{current:?}") {
            changed.push("flow");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hir::ValueCategory;
    use crate::program::LocalKind;
    use crate::types::Scalar;
    use hgl_source::{SourceMap, Span};

    // CTRL-5, CTRL-11, EXPR-5 and TIME-8: a reread can keep effects on
    // existing locals while discarding new declarations and their facts.
    #[test]
    fn rollback_can_keep_the_enclosing_path() {
        let mut sources = SourceMap::new();
        let file = sources.add("m.hgl", "ab").unwrap();
        let at = Location::new(file, Span::new(0, 1));
        let nested_at = Location::new(file, Span::new(1, 2));
        let local = Local {
            name: "a".into(),
            at,
            kind: LocalKind::Var,
            ty: Type::Scalar(Scalar::I64),
            category: ValueCategory::Value,
        };
        let saved = Flow {
            locals: vec![local.clone()],
            assigned: vec![false],
            declared: HashMap::from([(at, 0)]),
            present: vec![Fact::Present(0)],
            temporal: Some(1),
            ..Flow::default()
        };
        let mut read = saved.clone();
        read.locals[0].category = ValueCategory::Connection;
        read.locals.push(Local {
            at: nested_at,
            ..local
        });
        read.assigned = vec![true, true];
        read.declared.insert(nested_at, 1);
        read.aliases = HashMap::from([(0, 0), (1, 0)]);
        read.present = vec![Fact::Valid(1)];
        read.temporal = None;
        read.returned = true;

        let mut full = read.clone();
        full.restore(saved.clone(), false);
        assert_eq!(full.locals, saved.locals);
        assert_eq!(full.assigned, saved.assigned);
        assert!(full.aliases.is_empty());
        assert!(!full.returned);

        read.restore(saved.clone(), true);
        assert_eq!(read.locals.len(), 1);
        assert_eq!(read.locals[0].category, ValueCategory::Connection);
        assert_eq!(read.assigned, [true]);
        assert_eq!(read.aliases, HashMap::from([(0, 0)]));
        assert!(read.returned);

        for flow in [full, read] {
            assert_eq!(flow.declared, saved.declared);
            assert_eq!(flow.present, saved.present);
            assert_eq!(flow.temporal, saved.temporal);
        }
    }
}
