//! Lifting and capture: a value function called with connections, which
//! is wired as a node of its own (FN-6, FN-11), and `capture(callable,
//! args...)`, a temporal error boundary around a call (ERR-7, ERR-8); with
//! them the temporal form of an `error` and of a `result`, which a
//! capture's `.error` and a call that returns its failure as data
//! publish. A contextual read in a `when` fails the node with the error it
//! keeps (ERR-5). Part of the transpiler, the last stage; a family of the
//! dispatch point (`forms`). What core observes of a lifted call (LIFT-1 to
//! LIFT-22) follows from the node written here, and is noted beside it.
//!
//! | HGL | C++ |
//! | --- | --- |
//! | A lifted call, `scaled(value, factor: 2)` (FN-6) | a node of its own, a struct `lifted_00_` in the graph's struct, wired with `::hglrt::shared_node<lifted_00_>(wiring_, value, ::hgraph::Int{2})`: each argument that is a connection an input, and each other configuration, an `hgraph::Scalar`; its `eval` calls the function and publishes what it gives, each time it is evaluated; one that gives nothing is a sink |
//! | One that gives a `result<T, error>`, taken whole or as a `T?` (FN-3, ERR-15) | one node whose output is a bundle of both, and `::hglrt::field_port<0>` or `<1>` of it: the calls that take either share the node |
//! | A saved result given to a lifted call as a `T?` (FN-3, ERR-15) | the nullable its call publishes, `::hglrt::result_nullable<read_00_, ...>(wiring_, r)`, so that the lifted node is the one given the call itself; where no family writes a connection of the `T?`, the lifted node reads the result |
//! | An input that must be valid (FN-11) | `hgraph::In<"value", S>`, which hgraph evaluates the node only once valid, and read checked (TIME-1) |
//! | An input whose parameter has a default, or admits null (FN-11) | `hgraph::In<"factor", S, InputValidity::Unchecked>` under a name of its own, `input_00_`, and the value bound to the parameter's name at the top of `eval`: `::hglrt::fn_valid(input_00_) ? T{read} : T{default}`; T the parameter's `T?` where the input is a connection of T (TYPE-14) |
//! | A dictionary given to one, whose entries can have a size and no value (TIME-3, END-7) | the call runs only for a wake: `if (!(::hglrt::ticked(view) \|\| ...)) return;`, with a `::hglrt::LossWatch` of each input that has a default or admits null, kept in the node's state |
//! | A struct, a tuple, a fixed list or a window given to one, or in what is given, however deep (FN-11, FN-12) | the helper is not called where one is valid and not all valid: `if (!::hglrt::fn_admitted(view)) return;`, asked of every input before a value or a default is bound |
//! | `eval scale(value: [1, _, 3])` of a value function (TST-8) | the same node, given the replays of the traces as its inputs, at the scope of the test's namespace ahead of the test |
//! | `ok(quote)` of a connection (ERR-15) | a read node, whose input is `InputValidity::Unchecked`: it publishes the value `::hglrt::whole_if_held(input_)` gives as a success, and where that gives none clears its output and fails nothing |
//! | `let seen = capture(attempt, value)` (ERR-7) | a graph of its own for the call, a struct `captured_00_` in the graph's struct, wired by the library's capture boundary, `::hglrt::capture<captured_00_>(wiring_, value)` (`<hglrt/capture.h>`): a node of its own, which hgraph interns with no other, so that two given `0.0` and `-0.0` stay two |
//! | `seen.value`, `seen.error` (ERR-7) | `::hglrt::captured_value(seen)`, `::hglrt::captured_error(seen)` |
//! | A call that may return a designation: a `ref` result, or a graph that gives on one, an argument, a part of one or a selection (ERR-7, FN-16) | the graph of the call gives it apart, `::hglrt::designating<S>(wiring_, value)`, and a `REF` input given `seen.value` takes it (`::hglrt::designated`) |
//! | A call whose only designations are those of its arguments, `capture(same, price)` (ERR-8, FN-16) | `passes_designation` in its graph says which: the runtime keeps the designation apart only where one of them is given a reference, so `.value` of an ordinary argument is the boundary's own output |
//! | A temporal value of `error`, of `result<T, error>` | `TS<::hglrt::error>`, which includes private source locations; `TS<::hglrt::result<T>>`, a `std::expected` registered with hgraph as an atomic (`<hglrt/capture.h>`) |
//! | A cell of a trace of either (TST-5) | the value, `::hglrt::result<::hgraph::Int>{...}`, compared by its own equality, which excludes an error's provenance |
//! | A result read as its value in a `when` (ERR-5, ERR-8) | the result read as its success, and the node failed with its original error on failure, which keeps the context a retained error has |
//! | `failure.context`, and its `.node`, `.phase`, `.evaluation_time` (ERR-4) | `(failure).context`, a `std::optional` of hgraph's `ErrorContext`; its members of those names |
//! | `failure.message`, `failure.code`, `failure.context.phase` on a connection (ERR-4, FN-6) | a read node, as a lifted value read is: its input the error connection, its eval reads the payload and applies the parts, failing the node on a read of a null context (ERR-12) |
//! | A read that cannot fail: `trade.month` of a scalar (IDX-8), `is_ok(r)` (ERR-3), `failure.message` (ERR-4) | its read node, wired with `::hglrt::shared_node<read_00_>`: equal reads of one connection are one node in a graph (FN-3) |
//!
//! Native positional packs give each packed argument its own runtime
//! slot (FN-8), including Boolean chains (OPS-5).

use super::Emitter;
use super::equality::Written;
use super::forms::Family;
use super::given::{Given, HeldBack};
use super::graphs::{Printer, WIRING};
use super::names;
use super::nodes::{Context, Kind, OUT, ResultForm, ResultForms, Role, START_NOW, STATE};
use super::reasons;
use super::statements::Scope;
use super::values::INDENT;
use crate::runtime;
use hgl_analyser::hir::{ErrorPart, Expr, ExprKind, Publication};
use hgl_analyser::{DeclarationKind, Type};
use hgl_diagnostics::Location;
use hgl_hgraph_plan::references::Demand;
use hgl_lower::reasons as lower;
use hgl_lower::selection::Output;
use hgl_lower::types::may_hold_back;
use hgl_lower::wire::{self, Admits, Capture, Lifted, Operand, Read, ReadKind, watches_failure};

/// The whole value that a node making a success of its input has read, an
/// optional (ERR-15).
const WHOLE: &str = "whole_";

/// FN-3, ERR-15: a held result read as its nullable and no more. This read
/// cannot fail, so no place of a failure tells two of them apart.
fn is_shared_nullable(reads: &[Read]) -> bool {
    matches!(reads, [read] if read.kind == ReadKind::OrNull)
}

/// FN-3, FN-6: reads that cannot fail, so that no place of a failure tells two
/// equal ones apart (ERR-17): a property of a scalar (IDX-8), a tag test
/// (ERR-3) and a part of an error (ERR-4). The provider of a native type's
/// property can fail (NATIVE-6), and so does a read of a null context (ERR-12).
fn cannot_fail(reads: &[Read]) -> bool {
    reads.iter().all(|read| match read.kind {
        ReadKind::Property(_) => !read.input.scalar_properties().is_empty(),
        ReadKind::TagTest(_) | ReadKind::Part(_) => true,
        ReadKind::Raised(_)
        | ReadKind::OrNull
        | ReadKind::NullRead(_)
        | ReadKind::Tagged
        | ReadKind::Present
        | ReadKind::Compare(_) => false,
    })
}

impl Emitter<'_> {
    /// Fail on a new null or Err before checking admission or running
    /// a handler. A retained value is only read when needed (ERR-12, ERR-15).
    pub(super) fn check_read_tick(&mut self, reads: &[Read], view: &str, indent: &str) -> String {
        let first = &reads[0];
        let value = self.temporal_read(&first.input, view, first.input_at);
        let checked = self.apply_reader_chain(reads, &value);
        let library = runtime::NAMESPACE;
        format!(
            "{indent}if (::{library}::fn_modified({view}))\n{indent}{{\n\
             {indent}{INDENT}(void){checked};\n{indent}}}\n"
        )
    }

    /// ERR-4, ERR-12, ERR-15: print a separate reader at its use.
    pub(super) fn read_step(
        &mut self,
        scope: &mut Scope,
        printer: &mut Printer,
        of: &Result<Operand, wire::Unwritten>,
        reads: &[Read],
        other: Option<&Result<Operand, wire::Unwritten>>,
    ) -> Option<String> {
        let first = &reads[0];
        let last = reads.last()?;
        let library = runtime::NAMESPACE;
        if let ReadKind::Compare(equal) = first.kind {
            // TIME-9a.2: two values are compared whole. A null test asks the mark.
            let whole = other.and_then(|_| self.whole_nullable(&first.input));
            let compared = whole.as_ref().unwrap_or(&first.input);
            let Some(schema) = self.temporal_schema_of(compared) else {
                return Some(self.missing_reason(first.at, &reasons::NULLABLE_COMPARISON));
            };
            let mut port = printer.supply(self, scope, of);
            // EXPR-2, CTRL-14: C++ leaves call arguments unsequenced. Hold
            // the left port when either side can rebind a `var` the other
            // reads; a temporary is already held.
            let rebinds = |operand: Option<&Result<Operand, wire::Unwritten>>| {
                matches!(operand, Some(Ok(Operand::Temp { .. })))
            };
            if other.is_some() && !printer.holds(of) && (rebinds(Some(of)) || rebinds(other)) {
                port = Printer::hold(self, scope, "left", "auto", port);
            }
            scope.acted = true;
            return Some(if let Some(other) = other {
                // OPS-2: the payloads are compared by what `==` selects for
                // their type with the comparison's test candidates in view,
                // as value code compares them (`nullable_equality`).
                let same = match self.compared_by(first) {
                    Ok(same) => same,
                    Err(stand_in) => return Some(stand_in),
                };
                let right = printer.supply(self, scope, other);
                if whole.is_some() {
                    let site = self.source_location(first.at);
                    return Some(format!(
                        "::{library}::compare_given<{schema}, {equal}{same}>({WIRING}, {port}, {right}, {site})"
                    ));
                }
                format!(
                    "::hglrt::shared_node<::{library}::CompareNullable<{schema}, {equal}{same}>>({WIRING}, {port}, {right})"
                )
            } else {
                format!(
                    "::hglrt::shared_node<::{library}::CompareNull<{schema}, {equal}>>({WIRING}, {port})"
                )
            });
        }
        let port = printer.supply(self, scope, of);
        if first.kind == ReadKind::Present {
            let Some(input) = self.temporal_schema_of(&first.input) else {
                return Some(port);
            };
            let Some(output) = self.temporal_schema(&last.ty, last.at) else {
                return Some(port);
            };
            scope.acted = true;
            return Some(format!(
                "::hglrt::shared_node<::{library}::ProjectNullablePayload<{input}, {output}>>({WIRING}, {port})"
            ));
        }
        self.read_port(reads, &port)
    }

    /// OPS-2, TST-1: the third template argument of `CompareNullable` for
    /// `compare`, a comparison of two connections of one nullable type:
    /// empty where C++'s `==` of the optionals is OPS-2's, and otherwise
    /// `, equal_00_`, a struct written beside the graph's nodes whose
    /// `same` compares two optionals by what `==` selects for the payload
    /// (`equality`). `Err` holds the stand-in where that is refused.
    fn compared_by(&mut self, compare: &Read) -> Result<String, String> {
        let Type::Nullable(payload) = &compare.input else {
            return Ok(String::new());
        };
        let lambda = match self.nullable_structural_equality(
            (&compare.input, &compare.input),
            payload,
            (compare.test_candidates, compare.at),
        ) {
            Written::Same => return Ok(String::new()),
            Written::Lambda(lambda) => lambda,
            Written::Refused => return Err("0".to_string()),
        };
        let Some(held) = self.written_type(&compare.input, compare.at) else {
            return Err("0".to_string());
        };
        let name = if self.kind() == Some(Kind::Entry) {
            let unique = self.temporary();
            format!("{}{unique}_", self.entry_name("equal", compare.at))
        } else {
            names::temporary("equal", self.temporary())
        };
        let key = format!("nullable equality {held} {lambda}");
        let next = self.lifts.len();
        let comparison = names::string(&self.lifts.entry(key).or_insert(next).to_string());
        let text = format!(
            "struct {name}\n{{\n\
             {INDENT}static constexpr auto comparison_id = {comparison};\n\
             {INDENT}static bool same(const {held}& lhs, const {held}& rhs)\n\
             {INDENT}{{\n{INDENT}{INDENT}return ({lambda})(lhs, rhs);\n{INDENT}}}\n}};\n",
        );
        let Some(context) = self.temporal.as_mut() else {
            return Err(self.missing_reason(compare.at, &reasons::READ_OUTSIDE));
        };
        context.lifted.push(text);
        Ok(format!(", {name}"))
    }

    /// ERR-7: the child can project a port immediately after it enters.
    fn read_port(&mut self, reads: &[Read], port: &str) -> Option<String> {
        let first = &reads[0];
        let last = reads.last()?;
        // TIME-9a.2: the node reads the whole value of what was given.
        let whole = self.whole_nullable(&first.input);
        let port = match &whole {
            Some(_) => self.whole_nullable_port(port, first.input_at),
            None => port.to_string(),
        };
        let read = whole.as_ref().unwrap_or(&first.input);
        let input_schema = self.temporal_schema(read, first.input_at)?;
        let output_schema = self.temporal_schema(&last.ty, last.at)?;
        // Asked for a success too: it reports a type that no family reads.
        let mut input = self.temporal_read(read, "input_", first.input_at);
        if first.kind == ReadKind::Tagged {
            // ERR-15: `read_node` has read the whole value it asked for.
            input = format!("*::std::move({WHOLE})");
        }
        let value = self.apply_reader_chain(reads, &input);
        // FN-3: two uses of one result as its nullable are one endpoint, and so
        // are two equal reads that cannot fail. What such a read publishes, as
        // written, tells it from another read of the same input.
        let shared = if is_shared_nullable(reads) {
            Some(format!(
                "nullable of a result {input_schema} {output_schema}"
            ))
        } else if cannot_fail(reads) {
            Some(format!("read {input_schema} {output_schema} {value}"))
        } else {
            None
        };
        Some(self.read_node(last, &port, input_schema, output_schema, &value, shared))
    }

    /// The node that reads the connection on `port` and publishes what
    /// a read of it gives: `form` the read, of the input schema
    /// `input_schema` and the output schema `output_schema`, whose
    /// evaluation publishes `value`, already written as the read's.
    ///
    /// ERR-15: "a result that loses its value leaves the `T?` with none".
    /// The node that reads a result as a `T?`, its success's own type or
    /// not, also runs when its input is not valid, and then clears its own
    /// output (END-4).
    ///
    /// "Once the T is not valid or not whole, the result is cleared", and
    /// "the conversion raises no failure": the node that makes a T a success
    /// does the same while its input is not whole. It reads the T once, and
    /// publishes what that read gave (`whole_if_held`).
    ///
    /// Where the read has a key, `shared`, two of these nodes with one input and
    /// the same key are one in a graph, wherever each is written (FN-3). Where
    /// the call that gives a result publishes its nullable too, the read of that
    /// nullable is the connection published, and this node is only for a result
    /// from elsewhere.
    fn read_node(
        &mut self,
        form: &Read,
        port: &str,
        input_schema: String,
        output_schema: String,
        value: &str,
        shared: Option<String>,
    ) -> String {
        let publish = self.temporal_publish(&form.ty, OUT, value, form.at);
        let name = if self.kind() == Some(Kind::Entry) {
            let unique = self.temporary();
            format!("{}{unique}_", self.entry_name("read", form.at))
        } else {
            names::temporary("read", self.temporary())
        };
        let graph = &self.program.modules[self.module].path;
        let line = self.line_of(form.at);
        let label = names::string(&format!("{graph}:read:{line}"));
        let nullable_form = matches!(form.kind, ReadKind::OrNull | ReadKind::Raised(_))
            && matches!(form.ty, Type::Nullable(_));
        let library = runtime::NAMESPACE;
        let indent = INDENT.repeat(2);
        // What the node reads before it asks, and what tells it to clear.
        let clears = if nullable_form {
            Some((String::new(), format!("!::{library}::fn_valid(input_)")))
        } else if form.kind == ReadKind::Tagged {
            Some((
                format!("{indent}auto {WHOLE} = ::{library}::whole_if_held(input_);\n"),
                format!("!{WHOLE}.has_value()"),
            ))
        } else {
            None
        };
        let (policy, withdraw) = if let Some((read, missing)) = clears {
            (
                ", ::hgraph::InputValidity::Unchecked",
                format!(
                    "{read}{indent}if ({missing})\n{indent}{{\n\
                     {indent}{INDENT}if (::{library}::fn_valid({OUT})) ::{library}::fn_invalidate({OUT});\n\
                     {indent}{INDENT}return;\n{indent}}}\n"
                ),
            )
        } else {
            ("", String::new())
        };
        let mut published = Vec::new();
        if shared.is_some() && form.kind == ReadKind::OrNull {
            // A declared node or a source has one bundle, a lifted call another.
            let forms = [
                ResultForms::of(self, &form.input),
                ResultForms::of_lifted(self, &form.input),
            ];
            published.extend(
                forms
                    .iter()
                    .flatten()
                    .filter_map(ResultForms::with_nullable)
                    .map(str::to_owned),
            );
            published.dedup();
        }
        let (wire, specialization) = if let Some(key) = shared {
            let next = self.lifts.len();
            let number = names::string(&self.lifts.entry(key).or_insert(next).to_string());
            (
                "::hglrt::shared_node",
                format!("{INDENT}static constexpr auto specialization = {number};\n"),
            )
        } else {
            ("::hgraph::wire", String::new())
        };
        let text = format!(
            "struct {name}\n{{\n{specialization}\
             {INDENT}static constexpr auto name = {label};\n\
             {INDENT}static void eval(::hgraph::In<\"value\", {input_schema}{policy}> input_, ::hgraph::Out<{output_schema}> {OUT})\n\
             {INDENT}{{\n{withdraw}{INDENT}{INDENT}{publish}\n{INDENT}}}\n}};\n",
        );
        let Some(context) = self.temporal.as_mut() else {
            return self.missing_reason(form.at, &reasons::READ_OUTSIDE);
        };
        context.lifted.push(text);
        if !published.is_empty() {
            return format!(
                "::{library}::result_nullable<{name}, ::std::tuple<{}>>({WIRING}, {port})",
                published.join(", ")
            );
        }
        format!("{wire}<{name}>({WIRING}, {port})")
    }

    /// Apply a lowered sequence of reads to one payload, innermost first.
    pub(super) fn apply_reader_chain(&mut self, reads: &[Read], input: &str) -> String {
        let mut value = input.to_owned();
        for read in reads {
            value = match read.kind {
                ReadKind::Tagged => {
                    let Some(ty) = self.written_type(&read.ty, read.at) else {
                        return "0".into();
                    };
                    format!("{ty}{{{value}}}")
                }
                ReadKind::Raised(raise) => self.result_value(raise, &value, read.at),
                ReadKind::OrNull => format!("::{}::result_or_null({value})", runtime::NAMESPACE),
                ReadKind::NullRead(raise) => {
                    self.nullable_payload(raise, &value, &read.ty, read.at)
                }
                ReadKind::Part(part) => {
                    let member = match part {
                        ErrorPart::Message => "message",
                        ErrorPart::Code => "code",
                        ErrorPart::Context => "context",
                        ErrorPart::Node => "node",
                        ErrorPart::Phase => "phase",
                        ErrorPart::EvaluationTime => "evaluation_time",
                    };
                    format!("({value}).{member}")
                }
                // TYPE-2, TYPE-24: a property of a scalar is the library's
                // own. NATIVE-6: the module's function of the property.
                ReadKind::Property(member) => {
                    super::composites::scalar_property(&read.input, member, &value).unwrap_or_else(
                        || self.native_property_read(&read.input, member, &value, read.at),
                    )
                }
                // ERR-3: the tag of the whole result; a success holding
                // null is still a success.
                ReadKind::TagTest(true) => format!("({value}).has_value()"),
                ReadKind::TagTest(false) => format!("(!({value}).has_value())"),
                ReadKind::Present | ReadKind::Compare(_) => {
                    unreachable!("a nullable projection has its own port")
                }
            }
        }
        value
    }

    /// FN-3, ERR-15: the type of the nullable that a lifted call is given in
    /// place of the held result of `input`, read by a node of its own or
    /// published by the result's call. The lifted node is then the one given
    /// the nullable by a call. `None` keeps the read in the lifted node: one
    /// that can fail, whose place its failure names (ERR-17), and one of a
    /// nullable that has no connection here, as that of a tuple holding a list.
    fn nullable_apart<'a>(&mut self, input: &'a wire::Input, admit: &Admits) -> Option<&'a Type> {
        // An input with no fallback applies its read in the lifted body.
        if !is_shared_nullable(&input.reads) || admit.fallback.is_none() {
            return None;
        }
        let ty = &input.reads[0].ty;
        // TIME-9a: a node's result has the declared fields alone, and so no whole
        // value of an abstract struct for the lifted node.
        if self.keeps_given(ty) {
            return None;
        }
        self.temporal_schema_of(ty).map(|_| ty)
    }

    /// FN-6: print a lifted helper with the supplied physical ports and
    /// the ordinary body that lowering built from them.
    pub(super) fn lifted_step(
        &mut self,
        scope: &mut Scope,
        printer: &mut Printer,
        at: Location,
        lifted: &Lifted,
        sequenced: bool,
    ) -> Option<String> {
        let program = self.program;
        let origin = lifted.call.callee.declaration();
        let given = match self.given_arguments(lifted) {
            Ok(given) => given,
            Err(refused) => return Some(refused),
        };
        let (lifted, given) = match &given {
            Some((lifted, given)) => (lifted, given.as_slice()),
            None => (lifted, [].as_slice()),
        };
        let body = &lifted.body;
        let result = lifted.result.as_ref();
        let mut roles = Vec::new();
        let mut parameters: Vec<String> = Vec::new();
        let mut wired: Vec<String> = vec![WIRING.to_string()];
        let order = lifted.call.evaluation_order();
        // FN-3, EXPR-2: keep evaluation and SDK signature order. Only the
        // lookup views these saved arguments in bound parameter order.
        let mut slots = vec![0; order.len()];
        for (written, (slot, _)) in order.iter().enumerate() {
            slots[*slot] = written;
        }
        let observes_failures = order
            .iter()
            .any(|(_, input)| watches_failure(&input.reads).is_some());
        let mut checks = String::new();
        let mut admission = String::new();
        // What `eval` does before it calls the function, in this order:
        // `checks`, the failures newly published (ERR-12, ERR-15);
        // `admission`, FN-11's of every input; and `bindings`, the values
        // the inputs that need not be valid bind. A read while an input
        // still holds the call back could fail a call FN-11 does not make.
        let mut bindings = String::new();
        let indent = INDENT.repeat(2);
        let mut held_back = Vec::new();
        // FN-3: the parameters given a nullable read ahead of this node.
        let mut apart = Vec::new();
        // TIME-3: what woke the node, asked where a dictionary given to it can
        // change with no wake: the tests, and the watches of the inputs whose
        // loss the call runs for (LIFT-8).
        let mut asks_wake = false;
        let mut wakes: Vec<String> = Vec::new();
        let mut watches: Vec<String> = Vec::new();
        // UNIT-12: `eval` names and labels its parameters as the body it
        // holds reads them, two that share a name apart (FN-14, #3053).
        let mut lifted_scope = Scope::cold(program, body);
        for (id, ((slot, input), (local, admit))) in order
            .into_iter()
            .zip(body.locals.iter().zip(&lifted.admits))
            .enumerate()
        {
            let at = local.at;
            let name = lifted_scope.local(id);
            let label = lifted_scope.scalar_label(id);
            let watched = watches_failure(&input.reads);
            let nullable = admit
                .as_ref()
                .and_then(|admit| self.nullable_apart(input, admit));
            if nullable.is_some() {
                apart.push(input.parameter);
            }
            let argument = match admit {
                Some(admit) => {
                    let form = given.get(id).copied().unwrap_or(Given::AsDeclared);
                    let ty = nullable.unwrap_or(&admit.input);
                    let schema = self.temporal_schema(ty, at)?;
                    let whole = nullable.map_or(admit.holds_back, |ty| may_hold_back(program, ty));
                    let admitted = format!("::{}::fn_admitted", runtime::NAMESPACE);
                    let valid = format!("::{}::fn_valid", runtime::NAMESPACE);
                    let ticked = format!("::{}::ticked", runtime::NAMESPACE);
                    let sized = super::nodes::holds_sized_entries(program, ty);
                    asks_wake |= sized;
                    match &admit.fallback {
                        // FN-11: "Every other input must satisfy ordinary
                        // `valid(input)`": hgraph evaluates the node only
                        // once it is (LIFT-4). An unsized list is asked no
                        // more, of its length or its elements (LIFT-1,
                        // LIFT-9, LIFT-10, LIFT-20, LIFT-21).
                        None => {
                            // END-7: hgraph calls a dictionary valid that has
                            // only entries with a size and no value.
                            wakes.push(format!("{ticked}({name})"));
                            if form != Given::Composite && !whole && (observes_failures || sized) {
                                admission
                                    .push_str(&format!("{indent}if (!{valid}({name})) return;\n"));
                            }
                            let policy = if observes_failures || form == Given::Composite {
                                // ERR-12 and ERR-15: observe failures even
                                // while another input is still invalid.
                                ", ::hgraph::InputValidity::Unchecked"
                            } else {
                                ""
                            };
                            parameters
                                .push(format!("::hgraph::In<{label}, {schema}{policy}> {name}"));
                            roles.push(Role::Input);
                            if let Some(form) = watched {
                                checks.push_str(&self.check_read_tick(form, &name, &indent));
                            }
                            if whole {
                                admission.push_str(&format!(
                                    "{indent}if (!{admitted}({name}))\n{indent}{{\n{indent}{INDENT}return;\n{indent}}}\n"
                                ));
                            }
                        }
                        // FN-11: "A lifted argument with a declared default
                        // does not require a valid input: bind the default
                        // when that input is invalid. Otherwise, an argument
                        // whose value contract admits null does not require
                        // a valid input: bind null when it is invalid ... A
                        // valid value, including a valid null, is supplied
                        // as published." (LIFT-2, LIFT-5 to LIFT-7, LIFT-16
                        // to LIFT-19). Its input is not required valid,
                        // and is as active as any other: "Fallback changes
                        // admission/binding, not activation" (LIFT-8).
                        Some(fallback) => {
                            let view = names::temporary("input", self.temporary());
                            parameters.push(format!(
                                "::hgraph::In<{label}, {schema}, ::hgraph::InputValidity::Unchecked> {view}"
                            ));
                            let loss = names::input_loss(id);
                            wakes.push(format!("{ticked}({view}, {loss})"));
                            watches.push(format!(
                                "{indent}const ::{}::LossWatch {loss}{{{view}, {STATE}.modify().of[{}], {STATE}.ref().started}};\n",
                                runtime::NAMESPACE,
                                watches.len()
                            ));
                            if let Some(form) = watched {
                                checks.push_str(&self.check_read_tick(form, &view, &indent));
                            }
                            roles.push(Role::Plain);
                            // TYPE-14: "A T is a value where a `T?` is
                            // expected": a connection of T given to a
                            // parameter written `T?` binds a `T?`, the value
                            // read or its fallback.
                            let raw = self.temporal_read(ty, &view, at);
                            let mut value = if nullable.is_some() {
                                raw
                            } else {
                                self.apply_reader_chain(&input.reads, &raw)
                            };
                            if let Some(list) = &admit.entries {
                                let Some(list_cpp) = self.named_type(list) else {
                                    return Some(self.missing_reason(
                                        at,
                                        reasons::with(&reasons::VALUE_TYPE, &[list]),
                                    ));
                                };
                                value = format!(
                                    "[](const auto& entries_) {{ return {list_cpp}(entries_.begin(), entries_.end()); }}({value})"
                                );
                            }
                            let cpp = self.written_type(&local.ty, at)?;
                            let fallback = printer.operand(self, scope, fallback)?;
                            // "one that is valid and not all valid binds no
                            // fallback, its default included, and the
                            // helper is not invoked" (LIFT-11, LIFT-12).
                            if whole {
                                admission.push_str(&format!(
                                    "{indent}if ({valid}({view}) && !{admitted}({view}))\n{indent}{{\n{indent}{INDENT}return;\n{indent}}}\n"
                                ));
                            }
                            bindings.push_str(&format!(
                                "{indent}[[maybe_unused]] const {cpp} {name} = {valid}({view}) ? {cpp}{{{value}}} : {cpp}{{{fallback}}};\n"
                            ));
                        }
                    }
                    let mut port = printer.supply(self, scope, &input.from);
                    if nullable.is_some() {
                        port = self.read_port(&input.reads, &port)?;
                    }
                    // TIME-9a.3: a structure query waits for concrete fields
                    // only where the graph knows a whole collection.
                    if matches!(form, Given::Structure | Given::Composite)
                        || (matches!(form, Given::Whole | Given::Nullable)
                            && admit.fallback.is_some())
                    {
                        port = Printer::hold(self, scope, "whole", "auto", port);
                        let held = HeldBack::of(self, id, &port, at, &indent, form);
                        admission.push_str(&held.admission);
                        if form == Given::Composite {
                            // FN-11, FN-12: the whole port is silent both for a gap
                            // and for an absent argument. Only the gap needs a read
                            // error after every other argument has been admitted.
                            let guard = &held.name;
                            let lib = runtime::NAMESPACE;
                            admission.push_str(&format!(
                                "{indent}if (!{valid}({name}) && ::{lib}::detail::guard_state({guard}) != ::{lib}::detail::unreadable) return;\n"
                            ));
                        }
                        bindings.push_str(&held.read);
                        held_back.push((slot, held));
                    }
                    form.wired(self, port, at)
                }
                None => {
                    let ty = &local.ty;
                    let cpp = self.written_type(ty, at)?;
                    let held = super::configuration::held(program, ty, &cpp);
                    parameters.push(format!("::hgraph::Scalar<{label}, {held}> {name}"));
                    roles.push(Role::Config);
                    let configured = printer.supply(self, scope, &input.from);
                    let configured = self.input_value(input, configured)?;
                    super::configuration::given(
                        program,
                        ty,
                        &cpp,
                        &format!("static_cast<{cpp}>({configured})"),
                    )
                }
            };
            // EXPR-2: a read ahead of this node is wired in its argument's turn.
            wired.push(
                if sequenced && (nullable.is_some() || !printer.holds(&input.from)) {
                    Printer::hold(self, scope, "argument", "auto", argument)
                } else {
                    argument
                },
            );
        }
        // FN-3, FN-11: only some arguments have an extra admission port.
        // Keep those ports in written order for eval, but look them up in
        // the same bound order as the whole values they accompany.
        let mut held_slots = std::collections::BTreeMap::new();
        for (slot, held) in held_back {
            held_slots.insert(slot, parameters.len());
            wakes.push(format!("::{}::ticked({})", runtime::NAMESPACE, held.name));
            parameters.push(held.parameter);
            wired.push(held.port);
        }
        slots.extend(held_slots.into_values());
        // State and output belong to eval only and have no call lookup slots.
        let mut start = String::new();
        if !asks_wake {
            watches.clear();
        } else if !watches.is_empty() {
            let library = runtime::NAMESPACE;
            let state = format!("::hgraph::State<::{library}::InputRecords> {STATE}");
            start = format!(
                "{INDENT}static void start({state}, ::hgraph::DateTime {START_NOW})\n{INDENT}{{\n\
                 {indent}{STATE}.set(::{library}::InputRecords{{{START_NOW}, ::std::vector<::{library}::InputRecord>({})}});\n\
                 {INDENT}}}\n",
                watches.len()
            );
            parameters.push(state);
        }
        // FN-3, ERR-15: a result given as data is published whole and as its
        // nullable by one node, whichever of the two this call takes.
        let (taken, raises) = match lifted.call.publishes.first() {
            None => (ResultForm::Whole, false),
            Some(Read {
                kind: ReadKind::Raised(_),
                ..
            }) => (ResultForm::Value, true),
            Some(read) => {
                // Reported at the read where the nullable has no connection.
                self.temporal_schema(&read.ty, read.at)?;
                (ResultForm::Nullable, false)
            }
        };
        let forms = match result {
            Some(result) if !raises => ResultForms::of_lifted(self, result),
            _ => None,
        };
        let mut declared = String::new();
        if let Some(forms) = &forms {
            parameters.push(forms.output_parameter());
            let whole = ResultForms::view(ResultForm::Whole);
            declared = format!("{indent}[[maybe_unused]] const auto {OUT} = {whole};\n");
        } else if let Some(result) = result {
            let schema = self.temporal_schema(result, at)?;
            parameters.push(format!("::hgraph::Out<{schema}> {OUT}"));
        }
        // FMT-6, FMT-9: a lift driven only by the cycle clock has no
        // input to wake it. Schedule its single publication like FN-3.
        if lifted.admits.iter().all(Option::is_none)
            && hgl_analyser::formatting::renderer(program, &lifted.call.callee).is_some()
        {
            start.push_str(&format!(
                "{INDENT}static constexpr bool schedule_on_start = true;\n"
            ));
        }
        let mut context = Context::new(Kind::Lifted, roles.len(), lifted_scope.local_names.clone());
        context.roles = roles;
        context.result = result.cloned();
        context.result_forms = forms.clone();
        // The losses are seen before a check can fail the evaluation (ERR-8).
        // The wake is asked before `admission`, which can walk a dictionary.
        let mut statements = declared;
        statements.push_str(&watches.concat());
        statements.push_str(&checks);
        if asks_wake {
            statements.push_str(&format!("{indent}if (!({})) return;\n", wakes.join(" || ")));
        }
        statements.push_str(&admission);
        statements.push_str(&bindings);
        self.pending.selected.set(lifted.call.instance);
        self.in_context(&mut context, |emitter| {
            emitter.statements(&mut lifted_scope, &body.statements, 2, &mut statements);
        });
        self.pending.selected.set(None);
        // A node of a graph is a struct in the graph's own, named as the
        // piece's temporaries are. One of an eval is written at the scope
        // of the test's namespace, ahead of the test, where every test of
        // the module writes its own: it is named by where its call is.
        let name = if self.kind() == Some(Kind::Entry) {
            self.entry_name("lifted", at)
        } else {
            names::temporary("lifted", self.temporary())
        };
        let callee_name = origin.map_or("anonymous function", |(module, declaration)| {
            program.modules[module].declarations[declaration]
                .name
                .as_str()
        });
        let graph = &program.modules[self.module].path;
        let line = self.line_of(at);
        let key = lifted.identity(self.program, self.instances, &apart);
        let next = self.lifts.len();
        let specialization = names::string(&self.lifts.entry(key).or_insert(next).to_string());
        let permutation = if slots.iter().copied().eq(0..slots.len()) {
            String::new()
        } else {
            let indices = slots.iter().map(usize::to_string).collect::<Vec<_>>();
            format!(
                "{INDENT}static constexpr ::std::array<::std::size_t, {}> slots{{{}}};\n",
                slots.len(),
                indices.join(", ")
            )
        };
        let text = format!(
            "// The call of `{callee_name}` on line {line}, lifted (FN-6).\n\
             struct {name}\n{{\n\
             {INDENT}static constexpr auto specialization = {specialization};\n{permutation}\
             {INDENT}static constexpr auto name = {};\n{start}\
             {INDENT}static void eval({})\n{INDENT}{{\n{statements}{INDENT}}}\n}};\n",
            names::string(&format!("{graph}:{callee_name}")),
            parameters
                .iter()
                .map(|parameter| format!("[[maybe_unused]] {parameter}"))
                .collect::<Vec<_>>()
                .join(", ")
        );
        if let Some(context) = self.temporal.as_mut() {
            context.lifted.push(text);
        }
        let called = format!("::hglrt::shared_node<{name}>({})", wired.join(", "));
        Some(match &forms {
            Some(forms) => forms.port(taken, &called),
            None => called,
        })
    }

    /// `capture(callable, args...)` of the call `call` (ERR-7: "In
    /// composition, `capture(callable, args...)` creates a temporal error
    /// boundary"), wired: a graph written for the call, a struct
    /// `captured_00_` in the context's `lifted`, which the
    /// library's boundary evaluates as a child graph with canonical errors
    /// (`::hglrt::capture`). Each argument that is a connection is a port
    /// of the child graph, and each other an `hgraph::Scalar` of it, in
    /// the order written; the child calls the callable with them. What an
    /// anonymous function captures follows them, crossing the same way
    /// (FN-14, FN-17).
    ///
    /// ERR-7: "Capturing a node covers its evaluation; capturing a graph
    /// covers failures that leave that subgraph. Each evaluation failure
    /// ticks its canonical error; before failure the stream is invalid,
    /// and later success leaves its retained error valid but unmodified."
    /// ERR-8: "Start/stop failures escape": the library's boundary gives
    /// an evaluation's failure to its error output and lets a start's and
    /// a stop's through.
    pub(super) fn capture_step(
        &mut self,
        scope: &mut Scope,
        printer: &mut Printer,
        at: Location,
        capture: &Capture,
        sequenced: bool,
    ) -> Option<String> {
        let program = self.program;
        // FN-17: an anonymous function has no declaration, and no name.
        let (producers, call) = capture.child.call();
        let mut callee_name = "fn";
        if let Some((module, declaration)) = capture.origin {
            let declared = &program.modules[module].declarations[declaration];
            if matches!(
                declared.kind,
                DeclarationKind::NativeCandidate(hgl_analyser::Role::Temporal, _)
            ) && !matches!(
                producers.last(),
                Some(hgl_lower::selection::Step::KeyedMap(_))
            ) && self.native_wiring_name(module, declaration).is_none()
            {
                return Some(self.missing_reason(at, &lower::CAPTURE_CALL));
            }
            callee_name = &declared.name;
        }
        let mut parameters = vec![format!("::hgraph::Wiring& {WIRING}")];
        let mut outer = vec![WIRING.to_string()];
        // ERR-8, EXPR-2: evaluate the option in the parent, before the arguments.
        if let Some(option) = &capture.restart {
            let value = printer.operand(self, scope, option)?;
            outer.push(Printer::hold(self, scope, "restart", "bool", value));
        }
        let constants = call.constant_inputs(producers);
        // ERR-7, TIME-10, FN-16: an input the call may give to a reference
        // input crosses as `REF<S>`, keeping the designation it arrives
        // with. One the call also projects crosses on both routes.
        let routes = hgl_hgraph_plan::references::capture_references(
            program,
            self.instances,
            scope.body,
            capture,
        );
        // ERR-7, TIME-9a.1: a single compilation is shared by the
        // initial and restart hosts. Pass concrete fields in the input slots.
        let mut carried = false;
        for ty in capture.inputs.iter().map(|input| &input.ty).chain(
            capture
                .child
                .gives
                .iter()
                .map(|output| output.ty(&scope.body.locals)),
        ) {
            if self.keeps_given(ty) {
                if !self.crosses_given(ty) {
                    return Some(self.missing_reason(at, &reasons::PLAIN_ABSTRACT));
                }
                carried = true;
            }
        }
        let mut given = Vec::new();
        let mut references = Vec::new();
        let mut designations = Vec::new();
        let mut value_watches = Vec::new();
        let mut unwatched = Vec::new();
        let mut passed = Vec::new();
        // UNIT-12: an anonymous function may capture two configurations of
        // one name (FN-14, #3053), each a scalar of the child under its own.
        let labels =
            names::distinct_labels(capture.inputs.iter().map(|input| match &input.source {
                wire::CaptureSource::Configuration(name) => Some(name.as_str()),
                wire::CaptureSource::Constant | wire::CaptureSource::Connection => None,
            }));
        for ((index, input), label) in capture.inputs.iter().enumerate().zip(&labels) {
            let name = names::temporary("input", self.temporary());
            let ty = &input.ty;
            // The argument, how the child reads it, and the separate
            // designation of an input on both routes, where it has one.
            let (argument, written, designation) = if let Some(label) = label {
                let cpp = self.written_type(ty, input.at)?;
                let label = names::string(label);
                let held = super::configuration::held(program, ty, &cpp);
                parameters.push(format!(
                    "[[maybe_unused]] ::hgraph::Scalar<{label}, {held}> {name}"
                ));
                let configured = printer.supply(self, scope, &input.from);
                let configured = match &input.from {
                    Ok(value) if constants.contains(&index) => {
                        self.constant_operand(value, configured)?
                    }
                    _ => configured,
                };
                let argument = super::configuration::given(
                    program,
                    ty,
                    &cpp,
                    &format!("static_cast<{cpp}>({configured})"),
                );
                (
                    argument,
                    super::configuration::read(program, ty, &name),
                    None,
                )
            } else {
                // ERR-8: an argument passed only as a designation can
                // still be a value argument of the captured callable.
                if input.restart_on_value
                    && routes.preserved.contains(&index)
                    && !routes.needs_dual_route(index)
                {
                    value_watches.push(format!("index == {index}"));
                }
                let port = self.capture_port(
                    scope,
                    printer,
                    &routes,
                    index,
                    input,
                    &name,
                    &mut parameters,
                    &mut references,
                )?;
                (port.argument, port.written, port.designation)
            };
            // EXPR-2: an argument asked about its route is evaluated once.
            let asked =
                routes.chosen.contains(&index) && !matches!(input.from, Ok(Operand::Local { .. }));
            let snapshot = (sequenced || asked) && !printer.holds(&input.from);
            let argument = if snapshot {
                Printer::hold(self, scope, "argument", "auto", argument)
            } else {
                argument
            };
            // Where the child has the designation of the input: its own port, or
            // the one apart, after every input.
            let mut place = index;
            if let Some((parameter, reference)) = designation {
                place = capture.inputs.len() + designations.len();
                // ERR-8.3: an ordinary argument restarts the part on its value's
                // ticks. The designation beside it is only the child's transport.
                if input.restart_on_value {
                    unwatched.push(format!("index == {place}"));
                }
                // EXPR-2: a designation with no port of its own is the
                // argument as it was evaluated.
                let reference = match reference {
                    Some(port) if snapshot => Printer::hold(self, scope, "argument", "auto", port),
                    Some(port) => port,
                    None => argument.clone(),
                };
                designations.push((parameter, reference));
            }
            if routes.passed.contains(&index) {
                passed.push(format!("index == {place}"));
            }
            let written = if routes.chosen.contains(&index) {
                // CTRL-13, FN-16: whether the argument has ticks of its own is
                // known where it is wired.
                let own = names::temporary("own", self.temporary());
                let label = names::string(&format!("own_{index}_"));
                let library = runtime::NAMESPACE;
                designations.push((
                    format!("[[maybe_unused]] ::hgraph::Scalar<{label}, bool> {own}"),
                    format!("::{library}::has_own_ticks({argument})"),
                ));
                format!(
                    "::{library}::captured_argument({WIRING}, {name}, {written}, {own}.value())"
                )
            } else {
                written
            };
            outer.push(argument);
            given.push((index, written));
        }
        // The designations of inputs on both routes follow every other input.
        for (parameter, argument) in designations {
            parameters.push(parameter);
            outer.push(argument);
        }
        let returned = match capture.child.gives.as_slice() {
            [Output::Returned(ty)] => Some((ty, self.temporal_schema(ty, capture.at)?)),
            _ => None,
        };
        // ERR-7, FN-16: the sample slot cannot carry a designation made
        // inside the child. Forwarded arguments are checked at wiring time.
        if routes.returned
            && routes.passed.is_empty()
            && returned
                .as_ref()
                .is_some_and(|(ty, _)| self.crosses_given(ty))
        {
            return Some(self.missing_reason(at, &reasons::PLAIN_ABSTRACT));
        }
        let result = match &returned {
            Some((_, schema)) => format!("::hgraph::Port<{schema}>"),
            None => "void".to_string(),
        };
        // ERR-7, FN-16: a call that may return a designation gives it to the
        // boundary beside its value.
        let demand = if routes.returned {
            Demand::Projected
        } else {
            Demand::Ordinary
        };
        let (before, inner) =
            Printer::callback_for(self, scope, (producers, call), &given, &references, demand);
        let inner = match (&returned, inner.reference) {
            (Some((_, schema)), reference) if routes.returned => {
                let ports = [Some(WIRING.to_string()), Some(inner.value), reference];
                let ports: Vec<_> = ports.into_iter().flatten().collect();
                let library = runtime::NAMESPACE;
                format!("::{library}::designating<{schema}>({})", ports.join(", "))
            }
            _ => inner.value,
        };
        let statement = if returned.is_some() {
            format!("return {inner};")
        } else {
            format!("{inner};")
        };
        let name = names::temporary("captured", self.temporary());
        let graph = &program.modules[self.module].path;
        let line = self.line_of(at);
        let told = |name: &str, indices: &[String]| {
            if indices.is_empty() {
                return String::new();
            }
            format!(
                "{INDENT}static constexpr bool {name}(std::size_t index) {{ return {}; }}\n",
                indices.join(" || ")
            )
        };
        let watches = [
            told("capture_watches_value", &value_watches),
            told("capture_ignores", &unwatched),
            told("passes_designation", &passed),
        ]
        .concat();
        let designates = if routes.returned {
            format!("{INDENT}static constexpr bool returns_designation = true;\n")
        } else {
            String::new()
        };
        let text = format!(
            "// The `capture` of `{callee_name}` on line {line} (ERR-7): the graph the\n\
             // library's boundary evaluates as its child.\n\
             struct {name}\n{{\n\
             {INDENT}static constexpr auto name = {};\n\
             {watches}{designates}{INDENT}static {result} compose({})\n{INDENT}{{\n{before}{INDENT}{INDENT}{statement}\n{INDENT}}}\n}};\n",
            names::string(&format!("{graph}:capture({callee_name})")),
            parameters.join(", ")
        );
        if let Some(context) = self.temporal.as_mut() {
            context.lifted.push(text);
        }
        self.piece.capture = true;
        let boundary = if carried {
            if capture.restart.is_none() {
                outer.insert(1, "true".to_string());
            }
            "given_capture"
        } else if capture.restart.is_some() {
            "capture_with_restart"
        } else {
            "capture"
        };
        let captured = format!("::{}::{boundary}<{name}>", runtime::NAMESPACE);
        let holds = self.holds(at, &[hgl_lower::services::ChildKind::Capture]);
        Some(holds.named(format!("{captured}({})", outer.join(", "))))
    }

    /// A connection crossing a `capture` boundary (ERR-7): the argument,
    /// what the child gives the call, and, for an input on both routes,
    /// the child's designation parameter and its separate port, if the
    /// parent has one. An input the call may give to a reference input
    /// crosses as `REF<S>`, keeping its designation (TIME-10, FN-16); one
    /// the call also projects crosses as `S` and again as `REF<S>` (EXPR-7).
    #[allow(clippy::too_many_arguments)]
    fn capture_port(
        &mut self,
        scope: &mut Scope,
        printer: &mut Printer,
        routes: &hgl_hgraph_plan::references::CaptureReferences,
        index: usize,
        input: &wire::CaptureInput,
        name: &str,
        parameters: &mut Vec<String>,
        references: &mut Vec<(usize, String)>,
    ) -> Option<CapturePort> {
        let preserved = routes.preserved.contains(&index);
        let dual = routes.needs_dual_route(index);
        let demand = if preserved && !dual {
            Demand::Reference
        } else {
            Demand::Projected
        };
        // FN-3: an ordinary argument forms its constant in the parent
        // before the child asks for the port schema.
        let constant = matches!(input.source, wire::CaptureSource::Constant)
            .then(|| printer.supply_with_demand(self, scope, &input.from, demand));
        let schema = self.temporal_schema(&input.ty, input.at)?;
        let mut ports = constant
            .unwrap_or_else(|| printer.supply_with_demand(self, scope, &input.from, demand));
        let refs = format!("::hgraph::REF<{schema}>");
        if dual {
            if ports.reference.is_none()
                && !printer.holds(&input.from)
                && !matches!(input.from, Ok(Operand::Local { .. }))
            {
                // EXPR-2: evaluate the argument once for both routes.
                ports.value = Printer::hold(self, scope, "argument", "auto", ports.value);
            }
            let reference = names::temporary("ref", self.temporary());
            parameters.push(format!("[[maybe_unused]] ::hgraph::Port<{schema}> {name}"));
            let written = if routes.chosen.contains(&index) {
                reference.clone()
            } else {
                references.push((index, format!("{reference}.as<{schema}>()")));
                name.to_string()
            };
            let parameter = format!("[[maybe_unused]] ::hgraph::Port<{refs}> {reference}");
            return Some(CapturePort {
                argument: ports.value,
                written,
                designation: Some((parameter, ports.reference)),
            });
        }
        if !preserved {
            parameters.push(format!("[[maybe_unused]] ::hgraph::Port<{schema}> {name}"));
            return Some(CapturePort {
                argument: ports.value,
                written: name.to_string(),
                designation: None,
            });
        }
        parameters.push(format!("[[maybe_unused]] ::hgraph::Port<{refs}> {name}"));
        let argument = match ports.reference {
            Some(reference) => {
                // The value half is still evaluated once (EXPR-2).
                if !matches!(input.from, Ok(Operand::Local { .. })) {
                    scope
                        .before
                        .push(format!("static_cast<void>({});", ports.value));
                }
                reference
            }
            None => ports.value,
        };
        Some(CapturePort {
            argument,
            written: format!("{name}.as<{schema}>()"),
            designation: None,
        })
    }
}

/// How one connection crosses a `capture` boundary (ERR-7).
struct CapturePort {
    /// What the parent gives the boundary.
    argument: String,
    /// What the child gives the call.
    written: String,
    /// For an input on both routes, the child's designation parameter and
    /// the parent's separate port of it, if the parent has one.
    designation: Option<(String, Option<String>)>,
}

/// The C++ type of `ty` where it is a type whose temporal form this
/// family writes: an `error`, and a `result` of a value and an error
/// (ERR-2, ERR-4), each an atomic of hgraph's.
fn atomic(emitter: &Emitter, ty: &Type) -> Option<String> {
    match ty {
        Type::Error | Type::Result { .. } => super::types::cpp_type(emitter.program, ty),
        _ => None,
    }
}

/// The lifting family: lifted calls, captures, the temporal forms of
/// `error` and `result`, and `?` in a `when`.
pub(super) struct Lifting;

impl Family for Lifting {
    fn schema(&self, emitter: &mut Emitter<'_>, ty: &Type) -> Option<String> {
        atomic(emitter, ty).map(|written| format!("::hgraph::TS<{written}>"))
    }

    // END-3: an atomic's delta is the value published, as a scalar's is.
    fn delta(
        &self,
        emitter: &mut Emitter<'_>,
        ty: &Type,
        view: &str,
        checked: bool,
    ) -> Option<String> {
        atomic(emitter, ty)?;
        let native = if checked {
            "fn_delta_value_checked"
        } else {
            "fn_delta_value"
        };
        Some(format!("::{}::{native}({view})", runtime::NAMESPACE))
    }

    // FN-3: a value wired as a constant, one publication when the graph
    // starts.
    fn constant(&self, emitter: &mut Emitter<'_>, ty: &Type, value: &str) -> Option<String> {
        let written = atomic(emitter, ty)?;
        Some(format!(
            "::{}::constant<{written}>({WIRING}, {value})",
            runtime::NAMESPACE
        ))
    }

    // TST-5: a cell is "written as a `return` is": an `error` and a
    // `result` publish whole, and a cell is the value, `ok(2)` or
    // `err(error(message: "m"))`, compared by its own equality, which
    // excludes an error's provenance (ERR-2, ERR-4).
    fn cell(
        &self,
        emitter: &mut Emitter<'_>,
        scope: &mut Scope<'_>,
        ty: &Type,
        value: &Expr,
        _publication: Publication,
    ) -> Option<String> {
        let written = atomic(emitter, ty)?;
        let value = emitter.expression(scope, value);
        Some(format!("{written}{{{value}}}"))
    }

    fn expression(
        &self,
        emitter: &mut Emitter<'_>,
        scope: &mut Scope<'_>,
        value: &Expr,
    ) -> Option<String> {
        match &value.kind {
            // ERR-4: "`.context` is a read-only nullable record of `.node:
            // str`, `.phase: str`, one of `"evaluate"`, `"start"`, and
            // `"stop"`, and `.evaluation_time: datetime`; a constructed
            // error has none". hgraph gives it where the error first fails
            // a node, and keeps it as it propagates.
            ExprKind::ErrorPart { base, part } => {
                let member = match part {
                    ErrorPart::Context => "context",
                    ErrorPart::Node => "node",
                    ErrorPart::Phase => "phase",
                    ErrorPart::EvaluationTime => "evaluation_time",
                    ErrorPart::Message | ErrorPart::Code => return None,
                };
                let base = emitter.expression(scope, base);
                Some(format!("({base}).{member}"))
            }
            _ => None,
        }
    }
}
