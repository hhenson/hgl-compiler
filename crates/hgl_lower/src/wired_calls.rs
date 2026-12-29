//! Which statements of a graph do work in wiring that can be told from its
//! absence or from its place among other work (FN-3). Part of lowering: where such
//! statements stand in or after the branches of a returning selection,
//! `selection` has a target do each once and in the order written (CTRL-5).
//!
//! [`acts`] finds the calls that wiring makes once: of the run's store, of
//! `write`, of a provider's function, a native type's property too, and of
//! `format`, which may read the wall clock (FN-9, DBG-2, NATIVE-6, NATIVE-7,
//! FMT-9). Any other ordinary value is the same however often it is evaluated.
//! [`matters`] finds those and what can fail: what is written after a failure
//! must not show (FN-3).
//!
//! Either answer may be yes for statements that do no such work, which costs a
//! target a second wiring of a branch, and is yes where the callee is not known.

use crate::calls::{
    LeftOut, applied_field_default, field_default, left_out, may_fail, reads_native,
};
use crate::graphs::switch_cases_cover;
use hgl_analyser::hir::{Argument, Callee, Expr, ExprKind, Node, Stmt, walk_statement_nodes};
use hgl_analyser::{DeclarationKind, Detail, LayoutChecks as _, Phase, Program, Role};

/// Core's functions that make such a call themselves: those of the store, the
/// one that writes to a process stream, and the formatters. A call of another
/// `get`, `has` or `format` is taken for one of core's.
const CORE: &[&str] = &[
    "get",
    "has",
    "put",
    "_store_put",
    "write",
    "format",
    "_format_value",
    "_format",
];

/// Whether wiring `statements`, and the graphs and value functions that they
/// call, can make a call that wiring has to make once.
pub(crate) fn acts(program: &Program, statements: &[Stmt]) -> bool {
    Search::new(program, false).statements(statements, false)
}

/// Whether wiring `statements`, and what they call, can make such a call or fail.
pub(crate) fn matters(program: &Program, statements: &[Stmt]) -> bool {
    Search::new(program, true).statements(statements, false)
}

struct Search<'p> {
    program: &'p Program,
    /// Whether work that can only fail is looked for too.
    failures: bool,
    /// The declarations followed, each once.
    seen: Vec<(usize, usize)>,
    /// The defaults being followed: of a parameter or a field, by its place in
    /// the declaration.
    defaults: Vec<(usize, usize, usize)>,
}

impl<'p> Search<'p> {
    fn new(program: &'p Program, failures: bool) -> Self {
        Self {
            program,
            failures,
            seen: Vec::new(),
            defaults: Vec::new(),
        }
    }

    /// `core` is true in the body of a function of core's, whose callees that an
    /// instance selects are core's operators.
    fn statements(&mut self, statements: &[Stmt], core: bool) -> bool {
        let mut nodes = Vec::new();
        walk_statement_nodes(statements, &mut |node| nodes.push(node));
        nodes.into_iter().any(|node| match node {
            Node::Expression(value) => self.expression(value, core),
            // CTRL-6: `switch.unmatched`. A temporal selector misses in a cycle.
            Node::Statement(Stmt::Switch {
                selector,
                cases,
                default: None,
                ..
            }) => {
                self.failures
                    && !selector.is_connection()
                    && !switch_cases_cover(self.program, &selector.ty, cases)
            }
            _ => false,
        })
    }

    /// The work of `value` itself, less that of the expressions in it.
    fn expression(&mut self, value: &Expr, core: bool) -> bool {
        match &value.kind {
            ExprKind::Call {
                callee,
                arguments,
                lifted,
                ..
            } => {
                // FN-6: a lifted call runs in its node, but for its configuration.
                (!lifted && self.callee(callee, core))
                    || self.omitted_parameters(callee, arguments, core)
            }
            // FN-17: a function given to a graph, which may call it.
            ExprKind::StaticCallable(callee) => self.callee(callee, core),
            ExprKind::DeferredBinary { .. } | ExprKind::DeferredNegation { .. } => !core,
            ExprKind::Construct {
                module,
                declaration,
                arguments,
                ..
            } => self.omitted_fields(value, (*module, *declaration), arguments, core),
            // NATIVE-6: a property is what its provider's function gives.
            ExprKind::Field { base, .. } => !value.is_connection() && reads_native(base),
            // LEX-12, UNIT-13: a named literal needs no check.
            ExprKind::Constant {
                module,
                declaration,
            } => {
                self.failures
                    && !crate::code::Constant::simple_initializer(
                        self.program,
                        *module,
                        *declaration,
                    )
            }
            // ERR-12, ERR-15, TYPE-1, TYPE-7, LEX-12.
            ExprKind::Index { .. }
            | ExprKind::NullRead { .. }
            | ExprKind::Raised { .. }
            | ExprKind::EnumFrom { .. }
            | ExprKind::DeferredEnumFrom(_)
            | ExprKind::Literal(_)
            | ExprKind::Sequence(_)
            | ExprKind::Pairs(_) => self.failures && !value.is_connection() && may_fail(value),
            _ => false,
        }
    }

    fn callee(&mut self, callee: &Callee, core: bool) -> bool {
        match (callee, callee.declaration()) {
            (Callee::Anonymous(function), _) => self.statements(&function.body.statements, core),
            (_, Some(declared)) => self.declared(declared),
            (_, None) => !core,
        }
    }

    /// UNIT-7, UNIT-8: the defaults of the parameters that a call leaves out,
    /// which are evaluated where it stands, those of a node's configuration too.
    fn omitted_parameters(&mut self, callee: &Callee, given: &[Argument], core: bool) -> bool {
        let program = self.program;
        let Some((module, declaration)) = callee.declaration() else {
            return false;
        };
        let Some(Detail::Callable(signature)) = program.modules[module].details.get(declaration)
        else {
            return false;
        };
        signature
            .parameters
            .iter()
            .enumerate()
            .any(|(slot, parameter)| {
                !given.iter().any(|given| given.parameter == Some(slot))
                    && match left_out(program, callee, slot, parameter) {
                        Some(LeftOut::Default(default)) => {
                            self.default((module, declaration, slot), &default, core)
                        }
                        _ => false,
                    }
            })
    }

    /// TYPE-5, UNIT-7: those of the fields that a construction leaves out.
    fn omitted_fields(
        &mut self,
        value: &Expr,
        (module, declaration): (usize, usize),
        given: &[Argument],
        core: bool,
    ) -> bool {
        let program = self.program;
        let Some(Detail::Struct(read)) = program.modules[module].details.get(declaration) else {
            return false;
        };
        let Some(types) = program.field_types(&value.ty) else {
            return false;
        };
        read.members
            .iter()
            .zip(&types)
            .enumerate()
            .any(|(slot, (member, ty))| {
                let Some(field) = member.default else {
                    return false;
                };
                if given.iter().any(|given| given.parameter == Some(slot)) {
                    return false;
                }
                let place = (module, declaration, slot);
                match applied_field_default(program, field, &value.ty, ty) {
                    Some(default) => self.default(place, &default, core),
                    // One that is not specialised here is refused where it is
                    // written; its declared form says what it does.
                    None => field_default(program, field)
                        .is_some_and(|default| self.default(place, &default.value, core)),
                }
            })
    }

    fn default(&mut self, place: (usize, usize, usize), value: &Expr, core: bool) -> bool {
        if self.defaults.contains(&place) {
            return false;
        }
        self.defaults.push(place);
        let found = self.statements(&[Stmt::Expr(value.clone())], core);
        self.defaults.pop();
        found
    }

    fn declared(&mut self, (module, declaration): (usize, usize)) -> bool {
        let program = self.program;
        let core = program.core() == Some(module);
        let unit = &program.modules[module];
        let declared = &unit.declarations[declaration];
        let phase = unit.phases.get(declaration).copied().flatten();
        // ERR-5: an ordinary call can fail. A graph's body says whether it can.
        if self.failures
            && declared.kind.role() != Some(Role::Temporal)
            && !matches!(phase, Some(Phase::Node | Phase::Graph))
        {
            return true;
        }
        if self.seen.contains(&(module, declaration)) {
            return false;
        }
        self.seen.push((module, declaration));
        if core && CORE.contains(&declared.name.as_str()) {
            return true;
        }
        if let DeclarationKind::NativeFunction(role) | DeclarationKind::NativeCandidate(role, _) =
            declared.kind
        {
            return !core && role == Role::Value;
        }
        // A node's hooks run in its cycles.
        if phase == Some(Phase::Node) {
            return false;
        }
        // FN-20: an `expect` line is evaluated where its graph is wired.
        unit.expectations
            .get(declaration)
            .is_some_and(|expected| !core && !expected.lines.is_empty())
            || unit
                .bodies
                .get(declaration)
                .and_then(Option::as_ref)
                .is_some_and(|body| self.statements(&body.statements, core))
    }
}
