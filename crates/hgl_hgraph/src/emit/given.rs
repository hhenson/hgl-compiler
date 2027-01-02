//! The struct that a connection of a graph was given as (TIME-9a), and the
//! tests, casts and proofs that ask for it (EXPR-34). Part of the transpiler,
//! the last stage: `graphs` prints each step of lowering, and asks here for
//! those of a struct. The library's side is `<hglrt/given.h>`.
//!
//! | HGL, in a graph | C++ |
//! | --- | --- |
//! | A connection declared as a plain abstract struct, `shape: Shape` | `::hgraph::Port<S>` of the fields that `Shape` declares, a specialization that holds the connection given beside them |
//! | `shape is Round`, `shape` plain (EXPR-34.8) | `::hglrt::graph_is<R>(shape, where)`, a `bool` as the graph is built |
//! | `let round = shape as Round` (EXPR-34.9) | `const auto round = ::hglrt::graph_cast<R>(shape, where);`, the connection itself or none |
//! | `round != null`, and `round` where that proves it | `round.present()`, `round.value()` |
//! | `round` or `shape as Round` anywhere else, a connection of `Round?` | `::hglrt::cast_port<F>(wiring_, round, where)`, the connection itself beside a null mark that is never valid, or the constant null |
//! | A connection declared as `Shape?` | `::hgraph::Port<::hglrt::null_or<S>>`, which holds the connection given as that of a `Shape` does |
//! | `title(shape)` lifted, `==` and a lifted test of a `Shape?` | the node reads `atomic<Shape?>`, given `::hglrt::composite_port(wiring_, shape, where)`: the whole value of what was given, or the null |
//! | `held is Round`, `held as Round`, `held: atomic<Shape>` | a node, `::hglrt::struct_test<Round>(wiring_, held, where)` and `::hglrt::struct_cast<Round, Round?, F>(wiring_, held, where)`, which asks each value |
//! | `area(shape)` lifted | the node of the call reads `atomic<Shape>`, given `::hglrt::whole_port(wiring_, shape, where)`, and for a parameter with a fallback `held_back_port` too |
//! | `len(book)` lifted | the declared collection and `structure_held_back_port` for incomplete concrete children (TIME-9a.3, FN-11) |
//! | An `if` over a connection that takes or gives one | `::hglrt::GivenBranches<S>`, and `GivenBranches<S, true>` where it gives several (`control`) |
//! | A `dispatch` that chooses as the program runs, and takes or gives one beside its selector | `::hglrt::GivenBranches<S>` over the number of the implementation (`dispatch`) |
//! | The result of a `dispatch` that gives one | `::hglrt::declared_result(wiring_, result)` of each implementation's, which has the struct declared alone |
//! | `capture(f, shape)`, `reduce(f, shapes, seed)`, of a `Shape` or a `Shape?` | `::hglrt::given_capture<...>`, `::hglrt::given_list_reduce<...>`: each connection crosses as samples of the struct it was given, those of a `Shape?` beside its null mark |

use hgl_analyser::hir::{Expr, ExprKind, LocalId, Value};
use hgl_analyser::{DeclarationKind, Detail, EndpointShapes, NamedKind, Type};
use hgl_diagnostics::Location;
use hgl_lower::code::Value as Code;
use hgl_lower::selection::{Output, Step};
use hgl_lower::statement::Statement;
use hgl_lower::types::has_members;
use hgl_lower::wire::{Lifted, Operand, StructOp, Unwritten, Wire, Wired};

use super::Emitter;
use super::expressions::leaf;
use super::graphs::{HeldInputs, Printer, WIRING};
use super::nodes::Kind;
use super::reasons;
use super::statements::Scope;
use crate::runtime;

impl Emitter<'_> {
    /// The view of `value` in a hook, where it names an endpoint, or a part of
    /// one a loop binds, whose type has a plain abstract struct in it: there
    /// is no whole value to read (TIME-9a.3).
    fn structure_view(&mut self, scope: &mut Scope, value: &Expr) -> Option<String> {
        if !matches!(self.kind(), Some(Kind::Hook(_) | Kind::Lifted))
            || !self.keeps_given(&value.ty)
        {
            return None;
        }
        if let Some(view) = self.shown_view(scope, value) {
            return Some(view);
        }
        // An `atomic<Shape>` reads as a `Shape`, and is whole.
        let declared = super::endpoints::declared_child(self, scope, value)?;
        if !self.keeps_given(&declared) {
            return None;
        }
        let view = self.read_endpoint_view(scope, value)?;
        scope.read = true;
        scope.acted = true;
        Some(view)
    }

    /// TIME-7: a child with no delta passes nothing on, "and nothing fails".
    pub(super) fn structure_delta_view(
        &mut self,
        scope: &mut Scope,
        value: &Expr,
    ) -> Option<String> {
        let value = match &value.kind {
            ExprKind::CheckedChild {
                read,
                result: false,
                ..
            } => read,
            _ => value,
        };
        self.structure_view(scope, value)
    }

    /// TIME-1, ERR-14: a collection read checks the selected child before
    /// inspecting its structure (TIME-9a.3).
    pub(super) fn structure_read_view(
        &mut self,
        scope: &mut Scope,
        value: &Expr,
    ) -> Option<String> {
        let endpoint = match &value.kind {
            ExprKind::CheckedChild {
                read,
                result: false,
                ..
            } => read,
            _ => value,
        };
        let view = self.structure_view(scope, endpoint)?;
        scope.read = true;
        scope.acted = true;
        let at = self.source_location(value.at);
        Some(format!(
            "::{}::checked_structure_view({view}, {at})",
            runtime::NAMESPACE
        ))
    }

    /// The view of `value`, a name in [`Scope::shown`] or a child of one. `None`
    /// for a part of an ordinary value that a child holds, `shape.name[0]` or
    /// `event.at.hour`.
    pub(super) fn shown_view(&mut self, scope: &mut Scope, value: &Expr) -> Option<String> {
        let lib = runtime::NAMESPACE;
        if let Some(local) = value.local_read() {
            if !scope.shown.contains(&local) {
                return None;
            }
            let view = scope.local(local);
            // ERR-12: a test proved that a `V?` with children holds a V.
            return Some(if value.is_narrowed() && has_members(&value.ty) {
                format!("::{lib}::held_view({view})")
            } else {
                view
            });
        }
        match &value.kind {
            // TIME-9: a held null fails the read of a child of V.
            ExprKind::NullRead { value: read, .. } if has_members(&value.ty) => {
                let view = self.shown_view(scope, read)?;
                scope.read = true;
                scope.acted = true;
                let at = self.source_location(value.at);
                Some(format!("::{lib}::non_null_view({view}, {at})"))
            }
            // A property of a scalar (TYPE-2, TYPE-24) or of a native type
            // (NATIVE-6) is no child: it is read of the value its base holds.
            ExprKind::Field { base, member }
                if matches!(
                    base.ty,
                    Type::Named {
                        kind: NamedKind::Struct,
                        ..
                    }
                ) =>
            {
                let view = self.shown_view(scope, base)?;
                Some(format!("::{lib}::child<{member}>({view})"))
            }
            ExprKind::Index { base, index } => match &base.ty {
                Type::Tuple(_) => {
                    let ExprKind::Literal(Value::Int(position)) = index.kind else {
                        return None;
                    };
                    let view = self.shown_view(scope, base)?;
                    Some(format!("::{lib}::child<{position}>({view})"))
                }
                Type::List { .. } | Type::Dict { .. } => {
                    if !is_shown(scope, base) {
                        return None;
                    }
                    let select = |parent: &str, position: &str| {
                        if matches!(base.ty, Type::List { .. }) {
                            format!("::{lib}::child({parent}, {position})")
                        } else {
                            format!("::{lib}::keyed_child({parent}, {position})")
                        }
                    };
                    // EXPR-2, IDX-2: evaluate a key written before its
                    // container ahead of the container's own selectors.
                    if super::endpoints::key_before_parent(base, index) {
                        let selected = super::names::temporary("selector", self.temporary());
                        let key = self.expression(scope, index);
                        let parent = self.shown_view(scope, base)?;
                        scope.read = true;
                        scope.acted = true;
                        let view = select(&parent, &selected);
                        return Some(format!(
                            "[&]() {{ const auto {selected} = {key}; return {view}; }}()"
                        ));
                    }
                    let parent = self.shown_view(scope, base)?;
                    let index_code = self.expression(scope, index);
                    // EXPR-2, EXPR-3: record the fallible selection before
                    // any outer selector runs.
                    let written = if self.held_read(scope, base, index) {
                        let held = super::names::temporary("parent", self.temporary());
                        let selected = super::names::temporary("selector", self.temporary());
                        let view = select(&held, &selected);
                        format!(
                            "[&]() {{ const auto& {held} = {parent}; const auto {selected} = {index_code}; return {view}; }}()"
                        )
                    } else {
                        select(&parent, &index_code)
                    };
                    scope.read = true;
                    scope.acted = true;
                    Some(written)
                }
                _ => None,
            },
            _ => None,
        }
    }

    /// TIME-9a.3: the read of an endpoint that has no whole value, for what
    /// asks for its keys or its size alone.
    pub(super) fn structure_read(&mut self, scope: &mut Scope, value: &Expr) -> Option<String> {
        let view = self.structure_read_view(scope, value)?;
        Some(
            if matches!(value.ty, Type::List { .. } | Type::Dict { .. }) {
                format!("::{}::structure({view})", runtime::NAMESPACE)
            } else {
                self.missing_reason(value.at, &reasons::PLAIN_ABSTRACT)
            },
        )
    }

    /// EXPR-34: `x is S`, `x as S`, and the read of a binding as the struct
    /// that a test proved, `inner` the value asked (struct_tests.h).
    pub(super) fn struct_question(
        &mut self,
        scope: &mut Scope,
        value: &Expr,
        inner: &Expr,
    ) -> String {
        if asks_a_struct(value)
            && let Some(asked) = self.struct_asked(scope, value)
        {
            return asked;
        }
        let asked = match &value.kind {
            ExprKind::StructTest { of, .. } => of,
            _ => &value.ty,
        };
        let mut held = self.expression(scope, inner);
        let Some(written) = self.written_type(asked, value.at) else {
            return "0".to_string();
        };
        // The library asks the C++ type, and a literal is of another: `3` is an
        // `int` where an `i64` is `::hgraph::Int`.
        if let Type::Scalar(_) = &inner.ty {
            let Some(own) = self.written_type(&inner.ty, inner.at) else {
                return "0".to_string();
            };
            held = format!("{own}({held})");
        }
        let question = match &value.kind {
            ExprKind::StructTest { .. } => "is_struct",
            ExprKind::StructCast { of, .. } => {
                // EXPR-34.9, TYPE-14: S? loses whether S was already nullable.
                let Some(target) = self.written_type(of, value.at) else {
                    return "0".to_string();
                };
                return format!(
                    "::{}::as_struct<{target}, {written}>({held})",
                    runtime::NAMESPACE
                );
            }
            ExprKind::ProvedStruct(_) => "proved_struct",
            _ => return self.missing_reason(value.at, &reasons::STRUCT_TEST),
        };
        format!("::{}::{question}<{written}>({held})", runtime::NAMESPACE)
    }

    /// True where a connection of `ty` has a plain abstract struct in it, so
    /// that a graph keeps what it was given (TIME-9a.3: "`Shape` or `Shape?`").
    pub(super) fn keeps_given(&self, ty: &Type) -> bool {
        ty.has_abstract_endpoint(self.program)
    }

    /// The type a node reads the whole of a connection of `ty` as, where `ty` is
    /// the nullable of a plain abstract struct: an `atomic` of it, given by
    /// `composite_port` (TIME-9a.2).
    pub(super) fn whole_nullable(&self, ty: &Type) -> Option<Type> {
        let ty = ty.omission_removed();
        matches!(ty, Type::Nullable(inner) if self.plain_abstract(inner))
            .then(|| Type::Atomic(Box::new(ty.clone())))
    }

    /// True where a connection of `ty` takes its struct through a capture or a
    /// fold: a plain abstract struct, or the nullable of one (TIME-9a.1).
    pub(super) fn crosses_given(&self, ty: &Type) -> bool {
        self.plain_abstract(ty) || self.whole_nullable(ty).is_some()
    }

    /// The connection that a node which reads `atomic<Shape?>` is wired to, for
    /// `port` of a `Shape?` (TIME-9a.2).
    pub(super) fn whole_nullable_port(&mut self, port: &str, at: Location) -> String {
        let at = self.source_location(at);
        format!(
            "::{}::composite_port({WIRING}, {port}, {at})",
            runtime::NAMESPACE
        )
    }

    /// True where `ty` is itself a plain abstract struct.
    pub(super) fn plain_abstract(&self, ty: &Type) -> bool {
        let Type::Named {
            module,
            declaration,
            kind: NamedKind::Struct,
            ..
        } = ty.omission_removed()
        else {
            return false;
        };
        let unit = &self.program.modules[*module];
        unit.declarations[*declaration].kind == DeclarationKind::Struct
            && matches!(unit.details.get(*declaration), Some(Detail::Struct(_)))
            && hgl_lower::types::inherited(self.program, *module, *declaration)
    }

    /// EXPR-34.8, EXPR-34.9: `value`, a test of a connection or of a cast of
    /// one, as the `bool` that it is while the graph is built. Lowering wires
    /// what it asks. `None` for a test of a value.
    pub(super) fn struct_asked(&mut self, scope: &mut Scope, value: &Expr) -> Option<String> {
        let body = self.wired_inside(value.at)?;
        let [Statement { steps, .. }] = body.as_slice() else {
            return None;
        };
        let (Step::Wire(question), producers) = steps.split_last()? else {
            return None;
        };
        let Wired::Struct {
            of, ty, operation, ..
        } = &question.what
        else {
            return None;
        };
        let outer = std::mem::take(&mut scope.before);
        let mut printer = Printer::run(producers, HeldInputs::default());
        let asked = match operation {
            StructOp::Test => {
                self.struct_question_of(scope, &mut printer, "graph_is", of, ty, value.at)
            }
            StructOp::Presence(present) => {
                let cast = self.cast_of(scope, &mut printer, of, value.at);
                let not = if *present { "" } else { "!" };
                format!("({not}{cast}.present())")
            }
            _ => unreachable!("a question gives a `bool`"),
        };
        let wired = std::mem::replace(&mut scope.before, outer);
        if scope.conditional == 0 || wired.is_empty() {
            scope.before.extend(wired);
            return Some(asked);
        }
        // FN-3: the right of an `&&` wires nothing where it is not evaluated.
        Some(format!("[&] {{ {}\nreturn {asked}; }}()", wired.join("\n")))
    }

    /// The cast that `of` names: a `let` that holds one, or the cast itself.
    fn cast_of(
        &mut self,
        scope: &mut Scope,
        printer: &mut Printer,
        of: &Result<Operand, Unwritten>,
        at: Location,
    ) -> String {
        if let Some(name) = held_cast(scope, of) {
            return name;
        }
        match printer.cast_step(of) {
            Some((of, ty, at)) => self.struct_question_of(scope, printer, "graph_cast", of, ty, at),
            None => self.missing_reason(at, &reasons::STRUCT_TEST),
        }
    }

    /// `::hglrt::NAME<R>(port, where)`, R the form of the struct `ty`.
    fn struct_question_of(
        &mut self,
        scope: &mut Scope,
        printer: &mut Printer,
        name: &str,
        of: &Result<Operand, Unwritten>,
        ty: &Type,
        at: Location,
    ) -> String {
        let port = printer.projection_parent(self, scope, of);
        let Some(schema) = self.temporal_schema(ty, at) else {
            return "0".to_string();
        };
        let at = self.source_location(at);
        format!("::{}::{name}<{schema}>({port}, {at})", runtime::NAMESPACE)
    }

    /// EXPR-34.9: the declaration of `wire`, a `let` that holds a cast. True
    /// where it is one.
    pub(super) fn cast_declared(
        &mut self,
        scope: &mut Scope,
        printer: &mut Printer,
        wire: &Wire,
        indent: &str,
        text: &mut String,
    ) -> bool {
        let (
            Wired::Struct {
                of,
                ty,
                operation: StructOp::Cast,
                ..
            },
            Some(Output::Var(local)),
            Some(hgl_lower::wire::Declaration::Local(hgl_analyser::LocalKind::Let)),
        ) = (&wire.what, &wire.gives, &wire.declares)
        else {
            return false;
        };
        let cast = self.struct_question_of(scope, printer, "graph_cast", of, ty, wire.at);
        text.push_str(&format!(
            "{indent}[[maybe_unused]] const auto {} = {cast};\n",
            scope.local(*local)
        ));
        scope.casts.insert(*local);
        true
    }

    /// EXPR-34.9: `cast`, a cast to the struct `ty` that the graph has made, as a
    /// connection of `S?` for a reader that is no null test.
    pub(super) fn cast_port(&mut self, cast: &str, ty: &Type, at: Location) -> String {
        let nullable = Type::nullable(ty.clone());
        let Some(form) = self.temporal_schema(&nullable, at) else {
            return "0".to_string();
        };
        let at = self.source_location(at);
        format!(
            "::{}::cast_port<{form}>({WIRING}, {cast}, {at})",
            runtime::NAMESPACE
        )
    }

    /// The connection a step of a struct gives (EXPR-34).
    pub(super) fn struct_step(
        &mut self,
        scope: &mut Scope,
        printer: &mut Printer,
        wire: &Wire,
    ) -> String {
        let Wired::Struct {
            of,
            input,
            ty,
            operation,
            ..
        } = &wire.what
        else {
            unreachable!("asked of a struct's step")
        };
        let at = wire.at;
        let lib = runtime::NAMESPACE;
        match operation {
            StructOp::Proved => {
                let cast = self.struct_question_of(scope, printer, "graph_cast", of, ty, at);
                format!("{cast}.value()")
            }
            StructOp::LiftedTest => {
                let port = self.lifted_operand(scope, printer, of, input, at);
                let Some(asked) = self.written_type(ty, at) else {
                    return "0".to_string();
                };
                let site = self.source_location(at);
                format!("::{lib}::struct_test<{asked}>({WIRING}, {port}, {site})")
            }
            StructOp::LiftedCast => {
                let nullable = Type::nullable(ty.clone());
                let port = self.lifted_operand(scope, printer, of, input, at);
                let form = Type::atomic(nullable.clone());
                let (Some(target), Some(given), Some(schema)) = (
                    self.written_type(ty, at),
                    self.written_type(&nullable, at),
                    self.temporal_schema(&form, at),
                ) else {
                    return "0".to_string();
                };
                let site = self.source_location(at);
                format!(
                    "::{lib}::struct_cast<{target}, {given}, {schema}>({WIRING}, {port}, {site})"
                )
            }
            StructOp::Cast => {
                let cast = self.struct_question_of(scope, printer, "graph_cast", of, ty, at);
                self.cast_port(&cast, ty, at)
            }
            StructOp::Test | StructOp::Presence(_) => {
                unreachable!("a question gives a `bool` and no connection")
            }
        }
    }

    /// The connection of whole values that a lifted test or cast of `of`, of the
    /// type `input`, reads (EXPR-34.8, TIME-9a.2).
    fn lifted_operand(
        &mut self,
        scope: &mut Scope,
        printer: &mut Printer,
        of: &Result<Operand, Unwritten>,
        input: &Type,
        at: Location,
    ) -> String {
        let port = printer.supply(self, scope, of);
        if self.whole_nullable(input).is_some() {
            return self.whole_nullable_port(&port, at);
        }
        port
    }

    /// TIME-9a.2: a lifted call with the arguments that a graph takes whole of
    /// what they were given. The node reads each as an `atomic` of the struct.
    /// `None` where no argument is one, and `Err` where one is not written yet.
    pub(super) fn given_arguments(
        &mut self,
        lifted: &Lifted,
    ) -> Result<Option<(Lifted, Vec<Given>)>, String> {
        let kept = |emitter: &Self, ty: &Type| emitter.keeps_given(ty);
        if !lifted
            .admits
            .iter()
            .flatten()
            .any(|arg| kept(self, &arg.input))
        {
            return Ok(None);
        }
        let mut lifted = lifted.clone();
        let mut given = Vec::new();
        for (index, admits) in lifted.admits.iter_mut().enumerate() {
            let Some(admits) = admits.as_mut().filter(|arg| kept(self, &arg.input)) else {
                given.push(Given::AsDeclared);
                continue;
            };
            if let Some(whole) = self.whole_nullable(&admits.input) {
                // FN-11: as for `Given::Whole` below.
                if admits.fallback.is_none() {
                    lifted.body.locals[index].ty = whole.clone();
                }
                admits.input = whole;
                admits.holds_back = false;
                given.push(Given::Nullable);
            } else if !self.plain_abstract(&admits.input)
                && admits.structure_only
                && admits.fallback.is_none()
            {
                admits.holds_back = false;
                given.push(Given::Structure);
            } else if self.plain_abstract(&admits.input)
                || (admits.fallback.is_none()
                    && matches!(
                        admits.input,
                        Type::Named { .. } | Type::Tuple(_) | Type::List { .. }
                    ))
            {
                let plain = self.plain_abstract(&admits.input);
                // FN-11: the node of the whole value asks for all of it. Only a
                // fallback has to know why there is none.
                let whole = Type::Atomic(Box::new(admits.input.omission_removed().clone()));
                admits.input = whole.clone();
                if admits.fallback.is_none() {
                    lifted.body.locals[index].ty = whole;
                }
                admits.holds_back = false;
                given.push(if plain {
                    Given::Whole
                } else {
                    Given::Composite
                });
            } else {
                return Err(self.missing_reason(lifted.at, &reasons::PLAIN_ABSTRACT));
            }
        }
        Ok(Some((lifted, given)))
    }
}

/// How a lifted call's node takes an argument (TIME-9a.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Given {
    /// As its type is declared.
    AsDeclared,
    /// The whole value of the struct it was given.
    Whole,
    /// The same, or the null, of a nullable of a plain abstract struct.
    Nullable,
    /// A struct, tuple or list with concrete values for its abstract parts.
    Composite,
    /// Its keys or its size alone.
    Structure,
}

impl Given {
    /// The connection the node is wired to, for `port`.
    pub(super) fn wired(self, emitter: &mut Emitter, port: String, at: Location) -> String {
        let native = match self {
            Self::AsDeclared | Self::Structure => return port,
            Self::Whole => "whole_port",
            Self::Nullable | Self::Composite => "composite_port",
        };
        let at = emitter.source_location(at);
        format!("::{}::{native}({WIRING}, {port}, {at})", runtime::NAMESPACE)
    }
}

/// FN-11: "one that is valid and not all valid binds no fallback, its default
/// included, and the helper is not invoked." The input of a lifted call's node
/// that says so of an argument it takes whole, and the test of it in `eval`.
pub(super) struct HeldBack {
    /// The name of the input in `eval`.
    pub(super) name: String,
    /// The parameter of `eval`.
    pub(super) parameter: String,
    /// The connection wired to it.
    pub(super) port: String,
    /// The statement of `eval`.
    pub(super) admission: String,
    /// FN-12 checks that follow admission of every argument.
    pub(super) read: String,
}

impl HeldBack {
    /// That of the argument `id`, wired as `port`.
    pub(super) fn of(
        emitter: &mut Emitter,
        id: usize,
        port: &str,
        at: Location,
        indent: &str,
        given: Given,
    ) -> Self {
        let lib = runtime::NAMESPACE;
        let name = super::names::temporary("held_back", emitter.temporary());
        let at = emitter.source_location(at);
        // TIME-9: a null is whole, and has no V that could be held back.
        let port = if given == Given::Nullable {
            format!("::{lib}::held_port({port})")
        } else {
            port.to_string()
        };
        let (native, schema, held, read) = if matches!(given, Given::Structure | Given::Composite) {
            (
                "structure_held_back_port",
                "Int",
                format!("{name}.value() == ::{lib}::detail::incomplete"),
                format!("{indent}::{lib}::check_structure_read({name}, {at});\n"),
            )
        } else {
            let held = format!("{name}.value()");
            ("held_back_port", "Bool", held, String::new())
        };
        Self {
            parameter: format!(
                "::hgraph::In<\"held_back_{id}\", ::hgraph::TS<::hgraph::{schema}>, ::hgraph::InputValidity::Unchecked> {name}"
            ),
            port: format!("::{lib}::{native}({WIRING}, {port}, {at})"),
            admission: format!("{indent}if ({name}.valid() && {held}) return;\n"),
            read,
            name,
        }
    }
}

/// The name of the `let` that holds the cast `of` names.
pub(super) fn held_cast(scope: &Scope, of: &Result<Operand, Unwritten>) -> Option<String> {
    match of {
        Ok(Operand::Local { local, .. }) if scope.casts.contains(local) => {
            Some(scope.local(*local))
        }
        _ => None,
    }
}

/// The typed form of `value`, a read of `local`.
pub(super) fn local_leaf(value: &Code, local: LocalId) -> Expr {
    leaf(value, ExprKind::Local(local))
}

/// True where `value` is a local in `scope.shown` or a child path rooted at
/// one, without evaluating any selector expression.
fn is_shown(scope: &Scope, value: &Expr) -> bool {
    if let Some(local) = value.local_read() {
        return scope.shown.contains(&local);
    }
    match &value.kind {
        ExprKind::NullRead { value: read, .. } if has_members(&value.ty) => is_shown(scope, read),
        ExprKind::Field { base, .. }
            if matches!(
                base.ty,
                Type::Named {
                    kind: NamedKind::Struct,
                    ..
                }
            ) =>
        {
            is_shown(scope, base)
        }
        ExprKind::Index { base, index } => match &base.ty {
            Type::Tuple(_) => {
                matches!(index.kind, ExprKind::Literal(Value::Int(_))) && is_shown(scope, base)
            }
            Type::List { .. } | Type::Dict { .. } => is_shown(scope, base),
            _ => false,
        },
        _ => false,
    }
}

/// True for a test that a graph may ask of a connection.
fn asks_a_struct(value: &Expr) -> bool {
    matches!(
        value.kind,
        ExprKind::StructTest { .. } | ExprKind::CastPresence { .. }
    )
}
