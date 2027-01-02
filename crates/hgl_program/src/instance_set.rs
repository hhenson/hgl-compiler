//! The instances of generic declarations, in one table. Part of the
//! analyser's output: the instance walk that checks a program's
//! `requires` (GEN-3, GEN-7) and the monomorphisation pass, which makes
//! each instance a target writes (GEN-2, `monomorphise`), read
//! the same entries.
//!
//! An instance is what one call makes of a declaration (GEN-2, GEN-13):
//! the declaration, what each generic parameter stands for, the function
//! given at each parameter of function type (FN-17), the entries its
//! packs hold (FN-8, FN-19), the const inputs a compile-time check reads
//! (FN-1), what answers each requirement it states (GEN-16), and whose
//! test candidates it sees (TST-1). [`InstanceKey`] is that identity,
//! compared and hashed as data. Two requests with one key are one
//! instance, made once: `Program::make_instance` reads its body and
//! keeps it, with what reading it reported ([`Faults`]), under an
//! [`InstanceId`]. Every stage asks by key and reads by ID; none reads a
//! body a second time to learn what the first reading reported.
//!
//! The table keeps the instances in the order they were first asked
//! for, so the output is the same from run to run.

use crate::{Program, TestCandidateScope, hir};
use std::cell::{Ref, RefCell};
use std::collections::{BTreeMap, HashMap};
use std::fmt::Write;
use std::sync::Arc;

use hgl_diagnostics::{Diagnostics, Location, Severity};

use crate::canonical::{canonical, canonical_argument};
use crate::hir::{
    Answer, Body, Callee, Expectations, Expr, ExprKind, PackInput, PackKey, TypePackArgument,
    Value, needs_pack_inputs, walk_statements,
};
use crate::limits::{Limit, Limits};
use crate::program_tables::StoreInputContext;
use crate::selections::{Outcome, Requested};
use crate::types::{Argument, Constant, ConstantValue, Detail, GenericKind, Signature, Type};

/// The default of [`Limit::TypeNesting`]. The analyser takes the number to
/// bound work that is no instance's argument: nested comparison orders and
/// rounds of equal types. [`bounded_instance_key`] reads the program's limit.
pub const NESTING: usize = Limits::DEFAULT.of(Limit::TypeNesting);

/// How deep `ty` nests one type in another: one for a type that holds
/// none. It is counted with a list of what is still to look at, and not
/// by a function calling itself, so a type of any depth is counted.
fn nesting<'t>(ty: &'t Type) -> usize {
    let mut deepest = 0;
    let mut waiting: Vec<(&'t Type, usize)> = vec![(ty, 1)];
    while let Some((ty, depth)) = waiting.pop() {
        deepest = deepest.max(depth);
        let mut inside = |part: &'t Type| waiting.push((part, depth + 1));
        match ty {
            Type::Named { arguments, .. } => {
                for argument in arguments {
                    if let Argument::Type(argument) = argument {
                        inside(argument);
                    }
                }
            }
            Type::Tuple(elements)
            | Type::PackMember {
                sequence: Some(elements),
                ..
            } => {
                elements.iter().for_each(&mut inside);
            }
            Type::List { element: inner, .. }
            | Type::Set(inner)
            | Type::Endpoint(inner)
            | Type::Atomic(inner)
            | Type::Delta(inner)
            | Type::Trace { cell: inner, .. }
            | Type::Nullable(inner)
            | Type::Keyed(inner, _)
            | Type::StripNull(inner)
            | Type::Expansion { pattern: inner, .. }
            | Type::RollingWindow { value: inner, .. } => inside(inner),
            Type::Dict { key, value } => {
                inside(key);
                inside(value);
            }
            Type::Result { value, error } => {
                inside(value);
                inside(error);
            }
            Type::Function(function) => function.types().for_each(&mut inside),
            Type::TypeValue
            | Type::Scalar(_)
            | Type::Parameter { .. }
            | Type::PackMember { .. }
            | Type::Signal
            | Type::Error
            | Type::ErrorContext
            | Type::Unknown
            | Type::Hole => {}
        }
    }
    deepest
}

/// The generic part of an instance's identity. `None` where the arguments are
/// past a limit of the program (GEN-13): the instance is not made, and is
/// reported as one past [`Limit::Instances`] is.
///
/// [`Limit::ArgumentText`] is how long they may be, written out: `S + S` in
/// `doubled<const S: str>` doubles a string at each instance.
/// [`Limit::TypeNesting`] is how deep a type in them may be: `list<T>` in
/// `nest<T>` nests a list in a list at each instance, and a type that deep is
/// not read further.
pub fn bounded_instance_key(
    limits: &Limits,
    callee: (usize, usize),
    generics: &[Argument],
    type_packs: &[TypePackArgument],
    answers: &[Answer],
) -> Option<String> {
    let deepest = limits.of(Limit::TypeNesting);
    if generics
        .iter()
        .any(|argument| matches!(argument, Argument::Type(ty) if nesting(ty) > deepest))
        || type_packs
            .iter()
            .flat_map(TypePackArgument::types_with_prefix)
            .any(|ty| nesting(ty) > deepest)
    {
        return None;
    }
    let key = generic_instance_key(callee, generics, type_packs, answers);
    (key.len() <= limits.of(Limit::ArgumentText)).then_some(key)
}

fn generic_instance_key(
    callee: (usize, usize),
    generics: &[Argument],
    type_packs: &[TypePackArgument],
    answers: &[Answer],
) -> String {
    let generics: Vec<String> = generics
        .iter()
        .map(|argument| match argument {
            Argument::Constant(constant) => format!("{:?}", constant.value),
            Argument::Type(ty) => format!("{:?}", by_value(ty)),
            Argument::NoResult => "no result".to_string(),
        })
        .collect();
    let packs = type_packs
        .iter()
        .map(|pack| {
            let reflected = pack.reflected.as_ref().map(|inputs| {
                let prefix = inputs
                    .prefix
                    .iter()
                    .map(|(key, ty)| (key, by_value(ty)))
                    .collect::<Vec<_>>();
                (inputs.fixed, prefix, inputs.numbered_by_place)
            });
            (
                pack.parameter,
                &pack.keys,
                pack.types.iter().map(by_value).collect::<Vec<_>>(),
                reflected,
            )
        })
        .collect::<Vec<_>>();
    format!("{callee:?}{generics:?}{packs:?}{answers:?}")
}

// ---- What a making call gives an instance, and what it is read as ----

/// The compile-time call inputs that specialize a declaration (FN-17, FN-19).
#[derive(Clone, Copy, Default)]
pub struct InstanceInputs<'a> {
    /// Each function supplied at an original parameter slot.
    pub functions: &'a [(usize, Callee)],
    /// Generic type and reflected packs of the declaration.
    pub type_packs: &'a [TypePackArgument],
    /// Concrete entries held by the caller's packs, including an empty shape.
    pub pack_inputs: Option<&'a [PackInput]>,
    /// Ordinary const inputs read by a compile-time check, by original slot.
    pub constants: &'a [ConstInput],
    /// The active test's module when reading this callable for a test run (TST-1).
    pub test_candidates: Option<crate::TestCandidateScope>,
}

/// A known ordinary const input that participates in the instance identity.
#[derive(Clone, Debug)]
pub struct ConstInput {
    /// The parameter's position in its declaration, including configuration.
    pub slot: usize,
    /// The normalized value, independent of the caller's spelling or location.
    pub value: Expr,
    /// The identity of the value for both analyser and lowering keys.
    pub key: String,
    /// This call's store route proves this input fixed, independently of
    /// other calls of the same declaration.
    pub store_fixed: bool,
}

/// Two inputs are one where their slot and value are (GEN-13: "each value
/// one constant"); where each was written does not tell them apart.
impl PartialEq for ConstInput {
    fn eq(&self, other: &Self) -> bool {
        self.slot == other.slot && self.key == other.key && self.store_fixed == other.store_fixed
    }
}

/// A specialized callable, with any reports from rechecking the uses
/// of an operator result whose type changed (GEN-7).
#[derive(Debug, Clone)]
pub struct CheckedInstance {
    /// The concrete signature used to read the body.
    pub signature: Signature,
    /// The body with its concrete types and callees.
    pub body: Body,
    /// FN-17, FN-19, GEN-39g.2: calls and references through a function
    /// parameter, whether resolved during spread binding or placement.
    pub parameter_sites: Vec<Location>,
    /// The declaration's `expect` lines, placed as the body is (FN-20):
    /// `None` for a declaration with none, and where they do not read in
    /// the instance: read again with its types (GEN-7), they report an
    /// error, which is the instance's own.
    pub expectations: Option<Expectations>,
    /// The instance read the body from its store root with concrete types.
    pub reread_body: bool,
    /// Written expressions the concrete reading drops (ERR-10).
    pub dropped: Vec<Location>,
    /// Pack-key branches selected by this body for folded dependencies (CTRL-16).
    pub selected_pack_branches: Vec<Location>,
    /// The types written in the branches that a test of a type selects here,
    /// each where it is written (GEN-7j).
    pub branch_types: Vec<(Location, Type)>,
    /// Checks made when a selected result differs from the admitting result.
    pub result_uses: Option<ResultUseChecks>,
    /// CTRL-6: labels of one `switch` of the placed body that come to
    /// one value. The generic pass could not judge a label that names a
    /// generic value parameter (CTRL-12); placement gives it the value
    /// the call passes (GEN-13).
    pub label_reports: Diagnostics,
}

/// The calls whose results changed and the checks their new types caused.
#[derive(Debug, Clone)]
pub struct ResultUseChecks {
    /// Written locations of the calls that selected a different result.
    pub changed_results: Vec<Location>,
    /// Type checks from reading the body with the selected results.
    pub reports: Diagnostics,
}

// ---- Store inputs (TIME-12, proposed) ----

/// Restores the outer store proof even when instance checking stops early.
pub struct StoreInputScope<'a> {
    contexts: &'a RefCell<Vec<StoreInputContext>>,
    depth: usize,
}

impl Drop for StoreInputScope<'_> {
    fn drop(&mut self) {
        self.contexts.borrow_mut().truncate(self.depth);
    }
}

impl Program {
    /// Keep store-only input provenance local to this making call's check.
    pub fn store_input_scope(
        &self,
        (module, declaration): (usize, usize),
        inputs: &[ConstInput],
    ) -> StoreInputScope<'_> {
        let mut context = StoreInputContext::default();
        if let Some(Detail::Callable(signature)) = self.modules[module].details.get(declaration) {
            context
                .fixed
                .extend(
                    inputs
                        .iter()
                        .filter(|input| input.store_fixed)
                        .filter_map(|input| {
                            signature
                                .parameters
                                .get(input.slot)
                                .map(|parameter| parameter.at)
                        }),
                );
            if !context.fixed.is_empty() {
                context.parameters.extend(
                    signature
                        .parameters
                        .iter()
                        .filter(|p| p.constant)
                        .map(|p| p.at),
                );
            }
        }
        let mut contexts = self.store_input_contexts.borrow_mut();
        let depth = contexts.len();
        contexts.push(context);
        StoreInputScope {
            contexts: &self.store_input_contexts,
            depth,
        }
    }
}

// ---- Test equalities (OPS-12, TST-1) ----

/// The requested output and the decision made with that request.
pub type Decision = (Option<Requested>, Outcome);

/// OPS-12: the equality checked in each concrete inequality default
/// for a particular module's visible candidates (TST-1).
#[derive(Clone, Debug, Default)]
pub struct TestEqualities(pub HashMap<(TestCandidateScope, Location), Decision>);

// ---- Nested HIR walks (FN-14, FN-19) ----

/// Whether a body needs its concrete pack inputs for a spread or entry read.
pub fn has_forwarded_calls(body: &crate::hir::Body) -> bool {
    statements_need_pack_inputs(&body.statements)
}

/// Whether checking these statements needs the instance's pack inputs.
pub fn statements_need_pack_inputs(statements: &[crate::hir::Stmt]) -> bool {
    let mut pending = false;
    walk_nested_calls(statements, &mut |value| {
        pending |= needs_pack_inputs(value);
    });
    pending
}

/// ERR-7, FN-17: whether a graph's body captures the call of a function
/// parameter whose category waits for the function it is given (FN-6).
pub fn captures_function_parameter(body: &Body) -> bool {
    let mut found = false;
    walk_nested_calls(&body.statements, &mut |value| {
        found |= matches!(
            &value.kind,
            ExprKind::Capture { call, .. } if call.category == crate::hir::ValueCategory::Unsettled
                && matches!(&call.kind, ExprKind::Call {
                    callee: Callee::Parameter { .. },
                    ..
                })
        );
    });
    found
}

/// Include anonymous bodies, which have their own local tables and
/// are separate from an ordinary HIR expression walk (FN-14).
pub fn visit_anonymous_bodies(value: &Expr, visit: &mut dyn FnMut(&Expr)) {
    visit(value);
    let callee = match &value.kind {
        ExprKind::Call { callee, .. } => callee,
        ExprKind::StaticCallable(callee) => callee,
        _ => return,
    };
    if let Callee::Anonymous(function) = callee {
        walk_nested_calls(&function.body.statements, visit);
    }
}

/// Walk expressions in the body and its nested anonymous functions.
pub fn walk_nested_calls(statements: &[crate::hir::Stmt], visit: &mut dyn FnMut(&Expr)) {
    crate::hir::walk_statements(statements, &mut |value| {
        visit_anonymous_bodies(value, visit)
    });
}

/// A type in an instance's key. TYPE-3 tells types apart by their
/// complete canonical arguments. Until the analyser compares types
/// structurally (hgl-compiler#1041) a whole type is its canonical text
/// ([`canonical`]). A type that is not whole, one that names a generic
/// parameter or an unknown type, is its written-out
/// structure with each constant held by its value.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum TypeKey {
    /// The canonical text of a whole type.
    Whole(String),
    /// The structure of a type that is not whole.
    Open(String),
    /// FN-17: a pack's entry that is a function given whole: the canonical
    /// text of its type, and which function it is.
    Function(String, Box<FunctionKey>),
    /// MAP-7, FN-1: a pack entry passed as an ordinary callback input.
    Ordinary(Box<TypeKey>, Option<String>),
}

impl TypeKey {
    /// The key of `ty`.
    pub fn of(program: &Program, ty: &Type) -> TypeKey {
        match canonical(program, ty) {
            Some(text) => TypeKey::Whole(text),
            None => TypeKey::Open(format!("{:?}", by_value(ty))),
        }
    }

    /// The key of a type a pack holds: a trace is the type it replays
    /// (TST-5), since an eval's target takes what its traces publish.
    fn in_pack(program: &Program, ty: &Type) -> TypeKey {
        TypeKey::of(program, ty.trace_payload().as_ref().unwrap_or(ty))
    }

    /// The key of an entry that a call gives a pack parameter (FN-8). A type
    /// alone does not say which function an entry of function type is.
    fn of_entry(program: &Program, entry: &PackInput) -> TypeKey {
        match (TypeKey::of(program, &entry.ty), &entry.function) {
            (TypeKey::Whole(text), Some(function)) => {
                TypeKey::Function(text, Box::new(FunctionKey::of(program, function)))
            }
            (TypeKey::Whole(text), None) if matches!(entry.ty, Type::Function(_)) => {
                TypeKey::Open(text)
            }
            (key, _) if entry.ordinary => TypeKey::Ordinary(
                Box::new(key),
                entry.constant.as_ref().map(|constant| constant.0.clone()),
            ),
            (key, _) => key,
        }
    }

    /// The canonical text of a whole type.
    pub fn whole(&self) -> Option<&str> {
        match self {
            TypeKey::Whole(text) | TypeKey::Function(text, _) => Some(text),
            TypeKey::Open(_) => None,
            TypeKey::Ordinary(key, _) => key.whole(),
        }
    }

    /// Whether a target can write what it stands for.
    fn is_whole(&self) -> bool {
        match self {
            TypeKey::Whole(_) => true,
            TypeKey::Open(_) => false,
            TypeKey::Function(_, function) => function.is_whole(),
            TypeKey::Ordinary(key, _) => key.is_whole(),
        }
    }
}

/// A constant in an instance's key: its value however it is written
/// (GEN-13: "each value one constant"), as [`crate::ConstantValue::key`]
/// gives it, or the declaration it is read from ([`declared_text`]). Any
/// other whose value is not known is its written-out structure.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ConstKey {
    /// The value of a known constant.
    Whole(String),
    /// The structure of a constant whose value is not known.
    Open(String),
}

impl ConstKey {
    fn of(program: &Program, constant: &Constant) -> ConstKey {
        match declared_text(program, &constant.value) {
            Some(text) => ConstKey::Whole(text),
            None => ConstKey::Open(format!("{:?}", constant.value)),
        }
    }
}

impl ConstantValue {
    /// TYPE-8, EXPR-7: the projection supplies its own box even when
    /// there is no conversion or required null read to mark it.
    pub fn is_box_projection(&self) -> bool {
        match self {
            Self::Field(_, _, source) | Self::Entry(_, _, source) => source.boxed,
            _ => false,
        }
    }

    /// TYPE-8, TYPE-14: whether this box is known to be present before its
    /// contents are evaluated, so that a required read of it checks nothing.
    pub fn is_present_box(&self) -> bool {
        match self {
            Self::Named { nullable, .. } => !nullable,
            Self::Entry(_, _, source) | Self::Field(_, _, source) => {
                source.boxed && !source.nullable
            }
            Self::Boxed(_, _, lifted) => !lifted,
            _ => false,
        }
    }

    /// TYPE-8, OPS-2: this deferred comparison, marked as one of two `any`.
    /// A value does not say whether a present box was declared `any` or
    /// `any?`, and the equality a program declares may be for one alone. The
    /// mark is a further required read around each operand, which the
    /// analyser's `box_read` never leaves around a present box or another
    /// read. A comparison without it is of two `any?`. Any other value is
    /// unchanged.
    pub fn with_required_boxes(self) -> Self {
        use hir::BinaryOperator::{Equal, NotEqual};
        let takes_mark =
            |value: &Self| matches!(value, Self::BoxRead(true, _)) || value.is_present_box();
        match self {
            Self::Binary(op @ (Equal | NotEqual), left, right)
                if takes_mark(&left) && takes_mark(&right) =>
            {
                Self::Binary(
                    op,
                    Box::new(Self::BoxRead(true, left)),
                    Box::new(Self::BoxRead(true, right)),
                )
            }
            value => value,
        }
    }

    /// What the mark of [`Self::with_required_boxes`] is around.
    pub fn marked_box(&self) -> Option<&Self> {
        match self {
            Self::BoxRead(true, inner)
                if matches!(**inner, Self::BoxRead(..)) || inner.is_present_box() =>
            {
                Some(inner)
            }
            _ => None,
        }
    }

    /// GEN-5, OPS-12: this operand of a comparison, marked to wait for the
    /// candidate that is selected in scope ([`Self::Compared`]). One with no
    /// value gives none to the comparison either, and is not marked. TST-1:
    /// `tests` is the position of the module whose test wrote the comparison.
    pub fn compared_operand(self, tests: Option<usize>) -> Self {
        match self {
            Self::Unevaluated | Self::Unknown | Self::Compared(..) => self,
            value => Self::Compared(Box::new(value), tests),
        }
    }

    /// TST-1: of a comparison that [`Self::compared_operand`] marked, the
    /// position of the module whose test wrote it. `None` inside for one that
    /// a module wrote, and for any other value.
    pub fn compared_in_tests(&self) -> Option<usize> {
        match self {
            Self::Binary(_, left, _) => match &**left {
                Self::Compared(_, tests) => *tests,
                _ => None,
            },
            _ => None,
        }
    }

    /// The operator and the operands, without their marks, of a comparison
    /// that [`Self::compared_operand`] marked.
    pub fn scoped_comparison(&self) -> Option<(hir::BinaryOperator, &Self, &Self)> {
        match self {
            Self::Binary(operator, left, right) => match (&**left, &**right) {
                (Self::Compared(left, _), Self::Compared(right, _)) => {
                    Some((*operator, left, right))
                }
                _ => None,
            },
            _ => None,
        }
    }

    /// The operands of a comparison that [`Self::with_required_boxes`]
    /// marked, without their marks.
    pub fn required_boxes(&self) -> Option<(&Self, &Self)> {
        use hir::BinaryOperator::{Equal, NotEqual};
        let Self::Binary(Equal | NotEqual, left, right) = self else {
            return None;
        };
        left.marked_box().zip(right.marked_box())
    }

    /// TYPE-8, TYPE-14: a comparison whose boxes depend on a declaration
    /// can be named and evaluated even though its Boolean is still unknown.
    pub fn boxed_comparison(
        &self,
        program: &Program,
    ) -> Option<(hir::BinaryOperator, &Self, &Self)> {
        use hir::BinaryOperator::{Equal, NotEqual};
        let Self::Binary(op @ (Equal | NotEqual), left, right) = self else {
            return None;
        };
        let operand = |value: &Self| match value {
            Self::Boxed(..) | Self::BoxRead(..) | Self::Null => true,
            value if value.is_box_projection() => true,
            Self::Named {
                module,
                declaration,
                ..
            } => matches!(
                program.modules[*module].details.get(*declaration),
                Some(Detail::Constant(ty)) if ty.is_any_box()
            ),
            _ => false,
        };
        (operand(left) && operand(right)).then_some((*op, left, right))
    }
}

/// The text of a constant in an instance's key. One held by its name, a
/// struct or what a call computes (UNIT-13), or a field or an entry of one,
/// is the declaration it is read from: "The constant has that one value wherever
/// it is read", so one instance reads one value. Two names of equal values
/// are two instances of a function, and a program that calls both gets what
/// it would of one (GEN-2). The instances of a service are not so: what
/// serves each is chosen by its value (SVC-3b), so who compares those asks
/// the analyser's `Program::arguments_may_be_one` too.
pub(crate) fn declared_text(program: &Program, value: &ConstantValue) -> Option<String> {
    let all = |values: &[ConstantValue]| {
        let mut texts = values
            .iter()
            .map(|value| declared_text(program, value))
            .collect::<Option<Vec<String>>>()?;
        // UNIT-13: names can tie before qualification. Sort whole entries
        // so each dictionary key stays with its value.
        if matches!(value, ConstantValue::Set(..) | ConstantValue::Dict(..)) {
            texts.sort_unstable();
        }
        Some(texts.join(", "))
    };
    match value {
        ConstantValue::BoxRead(required, value) => {
            let read = if *required { "any" } else { "any?" };
            Some(format!("{read}({})", declared_text(program, value)?))
        }
        // EXPR-6, GEN-8: keep each Boolean negation around the deferred
        // comparison in the instance key.
        ConstantValue::Unary(hir::UnaryOperator::Not, operand) => {
            Some(format!("not({})", declared_text(program, operand)?))
        }
        // EXPR-6, GEN-8, GEN-13: and each connective and comparison of boxes,
        // its operands in the order they are evaluated.
        ConstantValue::Binary(operator, left, right) => {
            use hir::BinaryOperator as Op;
            let compares_boxes = || value.boxed_comparison(program).is_some();
            let operation = match operator {
                Op::And => "and",
                Op::Or => "or",
                Op::Equal if compares_boxes() => "eq",
                Op::NotEqual if compares_boxes() => "ne",
                _ => return None,
            };
            Some(format!(
                "{operation}({}, {})",
                declared_text(program, left)?,
                declared_text(program, right)?
            ))
        }
        // LEX-12: one with its offset left out is no compile-time constant.
        ConstantValue::Named {
            module,
            declaration,
            offset_left_out: false,
            ..
        } => {
            let owner = &program.modules[*module];
            let declared = &owner.declarations[*declaration];
            // Two tests may each declare the name (TST-1).
            Some(owner.qualified_declaration_name(&declared.name, declared.test_owner))
        }
        ConstantValue::Boxed(ty, value, _) => Some(format!(
            "any<{}>({})",
            canonical(program, ty)?,
            declared_text(program, value)?
        )),
        ConstantValue::Octets { read, .. } => declared_text(program, read),
        ConstantValue::Field(of, name, _) => {
            Some(format!("{}.{name}", declared_text(program, of)?))
        }
        ConstantValue::Entry(of, key, _) => Some(format!(
            "{}[{}]",
            declared_text(program, of)?,
            declared_text(program, key)?
        )),
        // GEN-13, UNIT-13: a field can name a module constant, just
        // like a collection element. Qualify both the type and the names.
        ConstantValue::Struct(ty, fields) => {
            let entries = fields
                .iter()
                .map(|(name, field)| Some(format!("{name}: {}", declared_text(program, field)?)))
                .collect::<Option<Vec<_>>>()?;
            Some(format!(
                "{}({})",
                canonical(program, ty)?,
                entries.join(", ")
            ))
        }
        // An element is such a constant too. The brackets are `key`'s.
        ConstantValue::List(values) => Some(format!("[{}]", all(values)?)),
        ConstantValue::Tuple(values) => Some(format!("({})", all(values)?)),
        ConstantValue::Set(values, _) => Some(format!("set[{}]", all(values)?)),
        ConstantValue::Dict(values, _) => Some(format!("dict[{}]", all(values)?)),
        value => value.key(),
    }
}

/// What one generic parameter of an instance stands for.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum GenericArg {
    /// A type (GEN-2).
    Type(TypeKey),
    /// A constant (GEN-13).
    Value(ConstKey),
    /// The types of a generic pack, in binding order (GEN-10, GEN-17).
    Pack(PackArg),
    /// The inferred absence of a result (GEN-2).
    NoResult,
    /// A generic pack whose types the request does not give. Not whole.
    UnboundPack(Box<GenericArg>),
}

impl GenericArg {
    /// The identity of a single argument, including the structure of
    /// an open type or a constant whose value is still unknown (GEN-13).
    pub fn of(program: &Program, argument: &Argument) -> GenericArg {
        match argument {
            Argument::Type(ty) => GenericArg::Type(TypeKey::of(program, ty)),
            Argument::Constant(constant) => GenericArg::Value(ConstKey::of(program, constant)),
            Argument::NoResult => GenericArg::NoResult,
        }
    }

    fn is_whole(&self) -> bool {
        match self {
            GenericArg::Type(ty) => matches!(ty, TypeKey::Whole(_)),
            GenericArg::Value(value) => matches!(value, ConstKey::Whole(_)),
            GenericArg::Pack(pack) => pack.types.iter().all(|ty| ty.whole().is_some()),
            GenericArg::NoResult => true,
            GenericArg::UnboundPack(_) => false,
        }
    }

    /// The canonical text of a whole argument, as a target names an
    /// instance with it: a pack is `pack[T, U]`.
    pub fn text(&self) -> Option<String> {
        match self {
            GenericArg::Type(TypeKey::Whole(text)) | GenericArg::Value(ConstKey::Whole(text)) => {
                Some(text.clone())
            }
            GenericArg::Pack(pack) => {
                let types = pack
                    .types
                    .iter()
                    .map(|ty| ty.whole().map(str::to_string))
                    .collect::<Option<Vec<_>>>()?;
                Some(format!("pack[{}]", types.join(", ")))
            }
            GenericArg::NoResult => Some("<no result>".to_string()),
            _ => None,
        }
    }
}

/// The types a call gives one generic pack (GEN-10), with their keys
/// and any fixed inputs a reflected pack takes (GEN-17).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct PackArg {
    /// Each entry's key, in binding order.
    pub keys: Vec<PackKey>,
    /// Each entry's type, in binding order.
    pub types: Vec<TypeKey>,
    /// A reflected pack's fixed inputs: how many, each one's key and type,
    /// and how the positions among the keys count.
    pub reflected: Option<Reflected>,
}

/// A reflected pack's fixed inputs: how many, and each one's key, where
/// it has one, and type (GEN-17). The last part says how positions count
/// ([`ReflectedInputs::numbered_by_place`](crate::hir::ReflectedInputs)):
/// a function given on with the same keys can have others there (GEN-17a).
pub type Reflected = (usize, Vec<(Option<PackKey>, TypeKey)>, bool);

impl PackArg {
    fn of(program: &Program, pack: &TypePackArgument) -> PackArg {
        PackArg {
            keys: pack.keys.clone(),
            types: pack
                .types
                .iter()
                .map(|ty| TypeKey::in_pack(program, ty))
                .collect(),
            reflected: pack.reflected.as_ref().map(|inputs| {
                (
                    inputs.fixed,
                    inputs
                        .prefix
                        .iter()
                        .map(|(key, ty)| (key.clone(), TypeKey::in_pack(program, ty)))
                        .collect(),
                    inputs.numbered_by_place,
                )
            }),
        }
    }
}

/// What answers one requirement an instance states (GEN-16).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum AnswerKey {
    /// A candidate, with its own instance's arguments and answers.
    Candidate {
        /// The operator required.
        operator: (usize, usize),
        /// The candidate's module and declaration.
        declaration: (usize, usize),
        /// What each generic parameter of the candidate stands for.
        generics: Vec<GenericArg>,
        /// What answers each requirement the candidate states.
        requirements: Vec<AnswerKey>,
    },
    /// A requirement of the declaration the call is written in. Not whole.
    Stated(usize),
    /// Nothing read.
    Unread,
}

impl AnswerKey {
    fn of(program: &Program, answer: &Answer) -> AnswerKey {
        match answer {
            Answer::Candidate {
                operator,
                module,
                declaration,
                generics,
                type_packs,
                requirements,
                ..
            } => AnswerKey::Candidate {
                operator: *operator,
                declaration: (*module, *declaration),
                generics: generic_args(program, (*module, *declaration), generics, type_packs).0,
                requirements: requirements
                    .iter()
                    .map(|answer| AnswerKey::of(program, answer))
                    .collect(),
            },
            Answer::Stated(position) => AnswerKey::Stated(*position),
            Answer::Unread => AnswerKey::Unread,
        }
    }

    fn is_whole(&self) -> bool {
        match self {
            Self::Candidate {
                generics,
                requirements,
                ..
            } => {
                generics.iter().all(GenericArg::is_whole) && requirements.iter().all(Self::is_whole)
            }
            Self::Unread => true,
            Self::Stated(_) => false,
        }
    }

    /// The written-out form a target names an instance with. `None`
    /// where it is not whole. FN-17: it names each declaration by what it
    /// is, so an unrelated one changes nothing.
    pub fn text(&self, program: &Program) -> Option<String> {
        self.text_with(&|id| stable_declaration(program, id))
    }

    fn text_with(&self, name: &dyn Fn((usize, usize)) -> Option<String>) -> Option<String> {
        let mut text = String::new();
        self.write_text(name, &mut text)?;
        Some(text)
    }

    // GEN-13, GEN-16: write each answer once. Quoting the entire child
    // text at every level doubles its escapes at every forwarding step.
    fn write_text(
        &self,
        name: &dyn Fn((usize, usize)) -> Option<String>,
        text: &mut String,
    ) -> Option<()> {
        match self {
            AnswerKey::Candidate {
                operator,
                declaration,
                generics,
                requirements,
            } => {
                let generics = generics
                    .iter()
                    .map(GenericArg::text)
                    .collect::<Option<Vec<_>>>()?;
                let (operator, declaration) = (name(*operator)?, name(*declaration)?);
                // Frame nested headers by byte length. Even a source file
                // name containing brackets cannot change the tree shape.
                let header = format!("{operator}:{declaration}:{generics:?}");
                if !text.is_empty() {
                    write!(text, "{}:", header.len()).ok()?;
                }
                text.push_str(&header);
                text.push_str(":[");
                for answer in requirements {
                    answer.write_text(name, text)?;
                }
                text.push(']');
                Some(())
            }
            AnswerKey::Unread => {
                text.push_str("unread");
                Some(())
            }
            AnswerKey::Stated(_) => None,
        }
    }
}

/// The options of a service given as a function (SVC-3a item 3), as far
/// as they tell one instance from another. Two paths are two instances
/// of the service (SVC-3), so they are two functions. A `timeout` is a
/// value the function is handed, so only that there is one counts: the
/// instance has a parameter for it. MESH-9 and FN-18: each written mesh
/// option has a parameter too, and its name tells which default it replaces.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct OptionsKey {
    /// The path; `None` for the default instance.
    pub path: Option<String>,
    /// Whether a `timeout` is given.
    pub timeout: bool,
    /// Names of the supplied mesh options, in hidden parameter order.
    pub mesh: Vec<String>,
}

/// The function given at a parameter of function type (FN-17).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum FunctionKey {
    /// A function or candidate, with its own instance's parts.
    Declared {
        /// Its module and declaration.
        declaration: (usize, usize),
        /// What each generic parameter of it stands for.
        generics: Vec<GenericArg>,
        /// What answers each requirement it states.
        answers: Vec<AnswerKey>,
        /// The test module whose candidates it sees (TST-1).
        scope: Option<crate::TestCandidateScope>,
        /// The options of a service (SVC-3a item 3): `None` where it is
        /// given by its name alone.
        options: Option<OptionsKey>,
    },
    /// An anonymous function: where it is written, its types, how its
    /// enclosing declaration's instance specialises it, and what it
    /// calls (FN-14, FN-17). Its written-out form, until the analyser
    /// compares types structurally (hgl-compiler#1041).
    Anonymous {
        /// The written-out form.
        text: String,
        /// It holds a const input, its own or of a function it calls.
        constant: bool,
    },
    /// A callee with no instance identity of its own, as written. Not whole.
    Open(String),
}

impl FunctionKey {
    /// The key of the function `target`.
    pub fn of(program: &Program, target: &Callee) -> FunctionKey {
        anonymous_key(program, target, None).unwrap_or_else(|| declared_key(program, target))
    }

    /// Whether every part of it is whole.
    pub fn is_whole(&self) -> bool {
        match self {
            FunctionKey::Declared {
                generics, answers, ..
            } => {
                generics.iter().all(GenericArg::is_whole) && answers.iter().all(AnswerKey::is_whole)
            }
            FunctionKey::Anonymous { .. } => true,
            FunctionKey::Open(_) => false,
        }
    }

    /// The written-out form a target names an instance with, and
    /// whether it holds a const input. `None` where it is not whole.
    /// FN-17: an unrelated declaration changes nothing in it.
    pub fn text(&self, program: &Program) -> Option<(String, bool)> {
        match self {
            FunctionKey::Declared {
                declaration,
                generics,
                answers,
                scope,
                options,
            } => {
                let arguments = generics
                    .iter()
                    .map(GenericArg::text)
                    .collect::<Option<Vec<_>>>()?;
                let requirements = answers
                    .iter()
                    .map(|answer| answer.text(program))
                    .collect::<Option<Vec<_>>>()?;
                let declaration = stable_declaration(program, *declaration)?;
                let mut key = format!("{declaration}:{arguments:?}:{requirements:?}");
                if let Some(scope) = scope {
                    key.push(':');
                    key.push_str(&scope.text(program));
                }
                if let Some(OptionsKey {
                    path,
                    timeout,
                    mesh,
                }) = options
                {
                    key.push_str(&format!(":options:{path:?}:{timeout}"));
                    if !mesh.is_empty() {
                        key.push_str(&format!(":mesh:{mesh:?}"));
                    }
                }
                Some((key, false))
            }
            FunctionKey::Anonymous { text, constant } => Some((text.clone(), *constant)),
            FunctionKey::Open(_) => None,
        }
    }
}

/// A named callee's key: [`FunctionKey::Declared`] for a function or a
/// candidate, [`FunctionKey::Open`] for any other.
fn declared_key(program: &Program, target: &Callee) -> FunctionKey {
    let requirements = match target {
        Callee::Function { requirements, .. } | Callee::Candidate { requirements, .. } => {
            requirements
        }
        _ => return FunctionKey::Open(format!("{target:?}")),
    };
    let Some(declaration) = target.declaration() else {
        return FunctionKey::Open(format!("{target:?}"));
    };
    let (generics, arity) =
        generic_args(program, declaration, target.generics(), target.type_packs());
    if !arity {
        return FunctionKey::Open(format!("{target:?}"));
    }
    let options = match target.service_options() {
        None => None,
        Some(given) => {
            let path = match given.path.as_ref().map(|path| &path.kind) {
                None => None,
                Some(ExprKind::Literal(Value::Str(path))) => Some(path.clone()),
                // A path that names a generic parameter is known only in
                // an instance, which writes it out.
                Some(_) => return FunctionKey::Open(format!("{target:?}")),
            };
            // A generic value is supplied by the enclosing instance.
            for (_, value) in &given.mesh {
                let mut open = false;
                value.walk(&mut |part| open |= matches!(part.kind, ExprKind::GenericValue { .. }));
                if open {
                    return FunctionKey::Open(format!("{target:?}"));
                }
            }
            Some(OptionsKey {
                path,
                timeout: given.timeout.is_some(),
                mesh: given.mesh.iter().map(|(name, _)| name.clone()).collect(),
            })
        }
    };
    FunctionKey::Declared {
        declaration,
        generics,
        answers: requirements
            .iter()
            .map(|answer| AnswerKey::of(program, answer))
            .collect(),
        scope: target.test_candidates(),
        options,
    }
}

/// A declaration as the name of an instance gives it: of a function or a
/// requirement's answer, or of a target an anonymous function calls. FN-17:
/// unrelated declarations must not change it.
fn stable_declaration(program: &Program, (module, declaration): (usize, usize)) -> Option<String> {
    let module = program.modules.get(module)?;
    let declared = module.declarations.get(declaration)?;
    let file = module.files.get(declared.file)?;
    let file = program.file_name(file.file)?;
    let header = |declaration: &crate::Declaration| {
        declaration
            .owner
            .map(|owner| program.body_tree.owner(owner).callable_header.as_str())
            .unwrap_or_default()
    };
    let signature = header(declared);
    let ordinal = module.declarations[..declaration]
        .iter()
        .filter(|other| {
            other.file == declared.file
                && other.name == declared.name
                && other.test_owner == declared.test_owner
                && header(other) == signature
        })
        .count();
    let name = match declared.test_owner {
        Some(test) => format!("{}::{}", module.tests[test].name, declared.name),
        None => declared.name.clone(),
    };
    Some(format!("{file}::{name}:{signature}:{ordinal}"))
}

/// An anonymous function's written-out key, and whether it holds a
/// const input. `None` for a callee that is no anonymous function, or
/// one with a part that is not whole.
fn anonymous_key(
    program: &Program,
    target: &Callee,
    nested_call: Option<usize>,
) -> Option<FunctionKey> {
    let Callee::Anonymous(function) = target else {
        return None;
    };
    let whole = || -> Option<(String, bool)> {
        let types = function
            .body
            .locals
            .iter()
            .take(function.template.parameters.len() + function.captures.len())
            .map(|local| Some((canonical(program, &local.ty)?, local.category)))
            .collect::<Option<Vec<_>>>()?;
        let result = match &function.template.result {
            Some(result) => Some(canonical(program, result)?),
            None => None,
        };
        let generic_arguments = function
            .specialization
            .generics
            .iter()
            .map(|argument| canonical_argument(program, argument))
            .collect::<Option<Vec<_>>>()?;
        let payload = |ty: &Type| canonical(program, ty.trace_payload().as_ref().unwrap_or(ty));
        let type_packs = function
            .specialization
            .type_packs
            .iter()
            .map(|pack| {
                let types = pack.types.iter().map(payload).collect::<Option<Vec<_>>>()?;
                let prefix = pack
                    .reflected
                    .iter()
                    .flat_map(|inputs| &inputs.prefix)
                    .map(|(key, ty)| Some((key, payload(ty)?)))
                    .collect::<Option<Vec<_>>>()?;
                let by_place = (pack.reflected.as_ref()).map(|inputs| inputs.numbered_by_place);
                Some((pack.parameter, &pack.keys, types, prefix, by_place))
            })
            .collect::<Option<Vec<_>>>()?;
        let pack_inputs = function
            .specialization
            .pack_inputs
            .iter()
            .map(|entry| {
                Some((
                    entry.parameter,
                    &entry.key,
                    canonical(program, &entry.ty)?,
                    entry.ordinary,
                    entry.constant.as_ref().map(|constant| &constant.0),
                ))
            })
            .collect::<Option<Vec<_>>>()?;
        // The same source lambda may close over different static
        // functions when its enclosing function is specialized.
        let mut targets = Vec::new();
        walk_statements(&function.body.statements, &mut |expression| {
            let called = match &expression.kind {
                crate::hir::ExprKind::Call { callee, .. } => Some(callee),
                crate::hir::ExprKind::StaticCallable(callee) => Some(callee.as_ref()),
                _ => None,
            };
            if let Some(target) = called
                && !matches!(
                    target,
                    Callee::Unread | Callee::UnreadWithConnection | Callee::UnreadWithoutResult
                )
            {
                let key = anonymous_key(program, target, Some(targets.len()))
                    .unwrap_or_else(|| declared_key(program, target));
                targets.push(key.text(program));
            }
        });
        // A nested key is already encoded. Quoting it again would escape
        // the escapes at every level. Its byte length frames it as-is.
        let mut encoded = String::new();
        let pass_keys = &function.specialization.pack_pass_keys;
        let mut has_const =
            !function.specialization.const_inputs.is_empty() || !pass_keys.is_empty();
        for target in targets {
            let (target, target_has_const) = target?;
            has_const |= target_has_const;
            encoded.push_str(&format!("{}#{target}", target.len()));
        }
        for (slot, key) in &function.specialization.const_inputs {
            encoded.push_str(&format!("const[{slot}]:{}#{key}", key.len()));
        }
        if !pass_keys.is_empty() {
            encoded.push_str(&format!("pack passes:{pass_keys:?}"));
        }
        let at = function.at;
        let header = program
            .body_tree
            .files
            .iter()
            .find(|header| header.file == at.file)?;
        let site = match header.anonymous_starts.binary_search(&at.span.start) {
            Ok(ordinal) => ordinal.to_string(),
            // A nested adapter's call order is local to the enclosing
            // callback. An adapter keyed on its own uses its syntax site.
            Err(_) if let Some(call) = nested_call => format!("synthetic-{call}"),
            Err(_) => {
                let (owner, site) =
                    header
                        .items
                        .iter()
                        .chain(&header.examples)
                        .find_map(|&owner| {
                            let body = program.body_tree.owner(owner);
                            Some((body, program.body_tree.origin(body.sites.at(at)?)))
                        })?;
                format!("synthetic-{}-{}", owner.key.example, site.source_order)
            }
        };
        let key = format!(
            "anonymous:{}:{}:{}:{types:?}:{result:?}:{generic_arguments:?}:{type_packs:?}:{pack_inputs:?}:{encoded}",
            program.file_name(function.at.file)?,
            site,
            function.template.value,
        );
        Some((key, has_const))
    };
    Some(match whole() {
        Some((text, constant)) => FunctionKey::Anonymous { text, constant },
        None => FunctionKey::Open(format!("anonymous at {:?}", function.at)),
    })
}

/// One const input of an instance: its parameter's slot, its value
/// (GEN-13), and whether the making call's store route fixes it (TIME-12).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ConstEntry {
    /// The parameter's position in its declaration.
    pub slot: usize,
    /// The value, independent of how it is written.
    pub key: String,
    /// The making call's store route proves the input fixed.
    pub store_fixed: bool,
}

/// What an instance is (GEN-2, GEN-13, GEN-16, FN-8, FN-17, TST-1): the
/// identity `Program::make_instance` makes one instance for. It is
/// built from the request alone ([`Program::instance_key`]).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct InstanceKey {
    /// The declaration's module and its position there.
    pub declaration: (usize, usize),
    /// One for each generic parameter, in declared order (GEN-13); a
    /// pack parameter's entry is the pack's types.
    pub generics: Vec<GenericArg>,
    /// The packs the request gives at no generic pack parameter of the
    /// declaration: a reflected pack of a parameter (GEN-17).
    pub packs: Vec<(usize, PackArg)>,
    /// FN-17: the function given at each parameter of function type.
    pub functions: Vec<(usize, FunctionKey)>,
    /// FN-8, FN-19: the slot, key and type of each entry its pack
    /// parameters hold. `None` where the request does not say, or where
    /// the declaration has no pack its body reads.
    pub pack_entries: Option<Vec<(usize, PackKey, TypeKey)>>,
    /// FN-1: the const inputs a compile-time check reads, and no other.
    pub constants: Vec<ConstEntry>,
    /// GEN-16: what answers each requirement it states.
    pub answers: Vec<AnswerKey>,
    /// TST-1, UNIT-14: the view of the program's candidates it is read in.
    pub scope: Option<crate::TestCandidateScope>,
    /// Every part is whole and each generic and function parameter has
    /// its argument: a target can write the instance. Read from the
    /// parts above, so it does not tell two keys apart.
    whole: bool,
}

impl InstanceKey {
    /// Whether a target can write the instance: every type, constant,
    /// answer and function in it is whole, and the request gives each
    /// generic parameter and each parameter of function type.
    pub fn is_whole(&self) -> bool {
        self.whole
    }
}

/// The generic arguments of a call of `declaration` as keys, with each
/// generic pack's types from `type_packs`, and whether the call gives
/// one for each generic parameter.
fn generic_args(
    program: &Program,
    declaration: (usize, usize),
    generics: &[Argument],
    type_packs: &[TypePackArgument],
) -> (Vec<GenericArg>, bool) {
    let declared = match program
        .modules
        .get(declaration.0)
        .and_then(|module| module.details.get(declaration.1))
    {
        Some(Detail::Callable(signature)) => &signature.generics[..],
        // GEN-10d: a struct keeps its flat arguments. Its inferred packs
        // are keyed separately by Request::key, so replacing an argument
        // at a pack's declaration index could hide an ordinary argument.
        Some(Detail::Struct(read)) if !type_packs.is_empty() => {
            return (
                generics
                    .iter()
                    .map(|arg| GenericArg::of(program, arg))
                    .collect(),
                generics.len() == read.generics.len(),
            );
        }
        Some(Detail::Struct(read)) => &read.generics[..],
        _ => &[],
    };
    let keys = generics
        .iter()
        .enumerate()
        .map(|(index, argument)| {
            let pack = declared
                .get(index)
                .is_some_and(|generic| matches!(generic.kind, GenericKind::Pack { .. }));
            if !pack {
                return GenericArg::of(program, argument);
            }
            match type_packs.iter().find(|pack| pack.parameter == index) {
                Some(given) => GenericArg::Pack(PackArg::of(program, given)),
                None => GenericArg::UnboundPack(Box::new(GenericArg::of(program, argument))),
            }
        })
        .collect();
    (keys, generics.len() == declared.len())
}

/// True where every generic argument that `callee` gives its declaration is
/// known. False for one that is a constant the compiler does not work out
/// (UNIT-13).
pub fn whole_generics(program: &Program, callee: &Callee) -> bool {
    callee.declaration().is_none_or(|declaration| {
        let (generics, _) =
            generic_args(program, declaration, callee.generics(), callee.type_packs());
        generics.iter().all(GenericArg::is_whole)
    })
}

/// What a request says each of an instance's parts is, before it is
/// keyed.
#[derive(Clone, Copy)]
pub struct Request<'a> {
    /// The declaration, by module and position.
    pub declaration: (usize, usize),
    /// Its generic arguments.
    pub generics: &'a [Argument],
    /// The answers to its requirements.
    pub requirements: &'a [Answer],
    /// Its const inputs and what a pack takes.
    pub inputs: InstanceInputs<'a>,
}

impl Request<'_> {
    /// The request's key.
    pub fn key(&self, program: &Program) -> InstanceKey {
        self.key_with_functions(
            program,
            self.inputs
                .functions
                .iter()
                .map(|(slot, target)| (*slot, target)),
        )
    }

    /// Key a request with borrowed callable arguments in place of
    /// `inputs.functions`, before the pass decides whether to copy them (FN-17).
    pub fn key_with_functions<'a>(
        &self,
        program: &Program,
        targets: impl Iterator<Item = (usize, &'a Callee)>,
    ) -> InstanceKey {
        let (module, declaration) = self.declaration;
        let signature = match program
            .modules
            .get(module)
            .and_then(|unit| unit.details.get(declaration))
        {
            Some(Detail::Callable(signature)) => Some(signature),
            _ => None,
        };
        let (generics, arity) = generic_args(
            program,
            self.declaration,
            self.generics,
            self.inputs.type_packs,
        );
        let pack_generic = |index: usize| {
            signature
                .and_then(|signature| signature.generics.get(index))
                .is_some_and(|generic| matches!(generic.kind, GenericKind::Pack { .. }))
        };
        let packs: Vec<_> = self
            .inputs
            .type_packs
            .iter()
            .filter(|pack| !pack_generic(pack.parameter))
            .map(|pack| (pack.parameter, PackArg::of(program, pack)))
            .collect();
        let mut functions: Vec<_> = targets
            .map(|(slot, target)| (slot, FunctionKey::of(program, target)))
            .collect();
        functions.sort_by_key(|(slot, _)| *slot);
        let pack_entries = self.inputs.pack_inputs.map(|entries| {
            entries
                .iter()
                .map(|entry| {
                    (
                        entry.parameter,
                        entry.key.clone(),
                        TypeKey::of_entry(program, entry),
                    )
                })
                .collect::<Vec<_>>()
        });
        let constants: Vec<_> = self
            .inputs
            .constants
            .iter()
            .map(|input| ConstEntry {
                slot: input.slot,
                key: input.key.clone(),
                store_fixed: input.store_fixed,
            })
            .collect();
        let answers: Vec<_> = self
            .requirements
            .iter()
            .map(|answer| AnswerKey::of(program, answer))
            .collect();
        // FN-17: a target writes an instance only with the function each
        // parameter of function type is given.
        let functions_given = signature.is_none_or(|signature| {
            signature
                .parameters
                .iter()
                .enumerate()
                .filter(|(_, parameter)| matches!(parameter.ty, Type::Function(_)))
                .all(|(slot, _)| {
                    functions
                        .iter()
                        .any(|(given, key)| *given == slot && key.is_whole())
                })
        });
        let entries_whole = pack_entries
            .as_ref()
            .is_none_or(|entries| entries.iter().all(|(_, _, entry)| entry.is_whole()));
        let whole = arity
            && generics.iter().all(GenericArg::is_whole)
            && functions_given
            && entries_whole
            && answers.iter().all(AnswerKey::is_whole);
        InstanceKey {
            declaration: self.declaration,
            generics,
            packs,
            functions,
            pack_entries,
            constants,
            answers,
            scope: self.inputs.test_candidates,
            whole,
        }
    }
}

/// The position of an instance in the table, in the order it was first
/// asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct InstanceId(usize);

impl InstanceId {
    /// Its position in [`InstanceSet::instances`].
    pub fn index(self) -> usize {
        self.0
    }
}

/// What reading an instance's body reported, kept with the instance so
/// that each stage that reads the instance reads the same reports.
#[derive(Debug, Clone, Default)]
pub struct Faults {
    /// Placing its arguments: a configuration that does not fit the
    /// selected candidate (FN-18, GEN-16).
    pub placing: Diagnostics,
    /// Reading its body again with concrete types (GEN-7).
    pub body: Diagnostics,
}

/// Whether an instance was read with no error.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstanceState {
    /// Read with no error.
    Checked,
    /// Reading it reported an error ([`Faults`], or a check of its uses).
    Rejected,
}

/// One instance: its key, its generic-free signature and body, and what
/// reading them reported.
#[derive(Debug, Clone)]
pub struct Instance {
    key: InstanceKey,
    /// Its signature and body, once read.
    pub checked: CheckedInstance,
    faults: Faults,
}

impl Instance {
    /// What the instance is.
    pub fn key(&self) -> &InstanceKey {
        &self.key
    }

    /// Its signature, with the generic arguments in place.
    pub fn signature(&self) -> &Signature {
        &self.checked.signature
    }

    /// Its body, with the generic arguments in place, and each operation
    /// the declaration requires as the call of the candidate that
    /// answers it (GEN-16).
    pub fn body(&self) -> &Body {
        &self.checked.body
    }

    /// The declaration's `expect` lines, with the generic arguments in
    /// place as in [`Instance::body`] (FN-20): `None` for a declaration
    /// with none, and where they do not read in the instance, which
    /// reports why ([`Instance::reports`]) and a target declines.
    pub fn expectations(&self) -> Option<&crate::hir::Expectations> {
        self.checked.expectations.as_ref()
    }

    /// What reading it reported.
    pub fn faults(&self) -> &Faults {
        &self.faults
    }

    /// The reports of checks that judge the instance's own body: the
    /// placing and reading reports, the `switch` labels of the placed
    /// body (CTRL-6), and the uses of a result its selected candidate
    /// changed (GEN-7).
    pub fn reports(&self) -> impl Iterator<Item = &hgl_diagnostics::Diagnostic> {
        self.faults
            .placing
            .as_slice()
            .iter()
            .chain(self.faults.body.as_slice())
            .chain(self.checked.label_reports.as_slice())
            .chain(
                self.checked
                    .result_uses
                    .iter()
                    .flat_map(|uses| uses.reports.as_slice()),
            )
    }

    /// Whether it was read with no error.
    pub fn state(&self) -> InstanceState {
        if self
            .reports()
            .any(|report| report.severity == Severity::Error)
        {
            InstanceState::Rejected
        } else {
            InstanceState::Checked
        }
    }
}

/// The instances of a program, each made once (`Program::make_instance`).
#[derive(Debug, Clone, Default)]
pub struct InstanceSet {
    /// TST-1, OPS-12: optional observations of direct equality calls
    /// from test-scope rereads. Drained when the lexical report is built.
    pub test_equalities: Option<Box<TestEqualities>>,
    /// By [`InstanceId`], in the order first asked for.
    instances: Vec<Arc<Instance>>,
    /// Each key asked for, with its instance: `None` for a declaration
    /// that is no function or has no body.
    by_key: HashMap<InstanceKey, Option<InstanceId>>,
    /// The instances of each declaration, in the order first asked for.
    by_declaration: BTreeMap<(usize, usize), Vec<InstanceId>>,
    /// How many instances analysis made. Those after were made by the
    /// monomorphisation pass for a target.
    analysed: Option<usize>,
}

impl InstanceSet {
    /// The instances, in the order first asked for.
    pub fn instances(&self) -> &[Arc<Instance>] {
        &self.instances
    }

    /// The instance `id`.
    pub fn get(&self, id: InstanceId) -> &Arc<Instance> {
        &self.instances[id.0]
    }

    /// The instance made for `key`, if one was.
    pub fn find(&self, key: &InstanceKey) -> Option<InstanceId> {
        self.by_key.get(key).copied().flatten()
    }

    /// The instances of `declaration`, in the order first asked for.
    pub fn of_declaration(&self, declaration: (usize, usize)) -> &[InstanceId] {
        self.by_declaration
            .get(&declaration)
            .map_or(&[], Vec::as_slice)
    }

    /// Takes back what was entered for `key`, the last one entered.
    pub(crate) fn forget(&mut self, declaration: (usize, usize), key: &InstanceKey) {
        if let Some(Some(id)) = self.by_key.remove(key) {
            self.instances.truncate(id.0);
            if let Some(made) = self.by_declaration.get_mut(&declaration) {
                made.pop();
                if made.is_empty() {
                    self.by_declaration.remove(&declaration);
                }
            }
        }
    }

    /// Whether analysis made `id`. One made later was made by the
    /// monomorphisation pass for a target (`monomorphise`).
    pub fn analysed(&self, id: InstanceId) -> bool {
        self.analysed.is_none_or(|count| id.0 < count)
    }
}

impl Program {
    /// The key of the instance a request makes (GEN-2, GEN-13, GEN-16,
    /// FN-17, TST-1). Pack entries the body never reads, of a
    /// declaration with no pack parameter, take no part in it.
    pub fn instance_key(
        &self,
        declaration: (usize, usize),
        generics: &[Argument],
        requirements: &[Answer],
        inputs: InstanceInputs<'_>,
    ) -> InstanceKey {
        Request {
            declaration,
            generics,
            requirements,
            inputs: self.relevant_inputs(declaration, inputs),
        }
        .key(self)
    }

    /// What was entered for `key` ([`Program::enter_instance`]): `None`
    /// where it was not asked for yet, and `Some(None)` where it makes no
    /// instance.
    pub fn asked_instance(&self, key: &InstanceKey) -> Option<Option<InstanceId>> {
        self.instance_set.borrow().by_key.get(key).copied()
    }

    /// Enters what `key`, a request for `declaration`, makes, with what
    /// reading it reported, and gives its ID. What was entered for the key
    /// before stays. Called with the body read already: reading it can ask
    /// for other instances, and the table is borrowed here.
    pub fn enter_instance(
        &self,
        declaration: (usize, usize),
        key: InstanceKey,
        made: Option<(CheckedInstance, Faults)>,
    ) -> Option<InstanceId> {
        if let Some(found) = self.asked_instance(&key) {
            return found;
        }
        self.note_instance(declaration, &key);
        let mut set = self.instance_set.borrow_mut();
        let id = made.map(|(checked, faults)| {
            let id = InstanceId(set.instances.len());
            set.instances.push(Arc::new(Instance {
                key: key.clone(),
                checked,
                faults,
            }));
            set.by_declaration.entry(declaration).or_default().push(id);
            id
        });
        set.by_key.insert(key, id);
        id
    }

    /// The instance `id` (`Program::make_instance`).
    pub fn instance(&self, id: InstanceId) -> Arc<Instance> {
        Arc::clone(self.instance_set.borrow().get(id))
    }

    /// The program's instances. The table is borrowed until the result
    /// is dropped; `Program::make_instance` cannot run meanwhile.
    pub fn instances(&self) -> Ref<'_, InstanceSet> {
        self.instance_set.borrow()
    }

    /// Marks the end of analysis in the table ([`InstanceSet::analysed`]).
    pub fn close_instances(&self) {
        let mut set = self.instance_set.borrow_mut();
        let made = set.instances.len();
        let before = set.analysed.replace(made);
        self.note_undo(|| {
            move |program: &Program| program.instance_set.borrow_mut().analysed = before
        });
    }

    /// The inputs that decide an instance: pack entries count only for a
    /// declaration with a pack parameter, or a body that forwards packs
    /// and so reads them (FN-8, FN-19).
    pub fn relevant_inputs<'a>(
        &self,
        (module, declaration): (usize, usize),
        inputs: InstanceInputs<'a>,
    ) -> InstanceInputs<'a> {
        let Some(unit) = self.modules.get(module) else {
            return inputs;
        };
        let packs = matches!(
            unit.details.get(declaration),
            Some(Detail::Callable(signature))
                if signature.parameters.iter().any(|parameter| parameter.pack.is_some())
        );
        let forwards = unit
            .bodies
            .get(declaration)
            .and_then(Option::as_ref)
            .is_some_and(has_forwarded_calls);
        InstanceInputs {
            pack_inputs: inputs.pack_inputs.filter(|_| packs || forwards),
            ..inputs
        }
    }
}

/// `ty` with each constant in it, a size or a constant argument at any
/// depth, held by its value alone, as it is written put aside:
/// `list<i64, ((N + 1) % 2)>` at `N = 1` is `list<i64, 0>`. An
/// instance's key holds a type that is not whole so.
pub(crate) fn by_value(ty: &Type) -> Type {
    let constant = |constant: &Constant| Constant {
        text: String::new(),
        value: constant.value.clone(),
    };
    let part = |inner: &Type| Box::new(by_value(inner));
    match ty {
        Type::Named {
            widths,
            name,
            module,
            declaration,
            arguments,
            kind,
        } => Type::Named {
            widths: widths.clone(),
            name: name.clone(),
            module: *module,
            declaration: *declaration,
            arguments: arguments
                .iter()
                .map(|argument| match argument {
                    Argument::Type(ty) => Argument::Type(by_value(ty)),
                    Argument::Constant(given) => Argument::Constant(constant(given)),
                    Argument::NoResult => Argument::NoResult,
                })
                .collect(),
            kind: *kind,
        },
        Type::Tuple(elements) => Type::Tuple(elements.iter().map(by_value).collect()),
        Type::List { element, size } => Type::List {
            element: part(element),
            size: size.as_ref().map(constant),
        },
        Type::Set(inner) => Type::Set(part(inner)),
        Type::Endpoint(inner) => Type::Endpoint(part(inner)),
        Type::Atomic(inner) => Type::Atomic(part(inner)),
        Type::Delta(inner) => Type::Delta(part(inner)),
        Type::Nullable(inner) => Type::Nullable(part(inner)),
        Type::Keyed(inner, parts) => Type::Keyed(part(inner), parts.clone()),
        Type::Trace { cell, style } => Type::Trace {
            cell: part(cell),
            style: *style,
        },
        Type::Dict { key, value } => Type::Dict {
            key: part(key),
            value: part(value),
        },
        Type::RollingWindow {
            value,
            maximum,
            minimum,
        } => Type::RollingWindow {
            value: part(value),
            maximum: constant(maximum),
            minimum: minimum.as_ref().map(constant),
        },
        Type::Result { value, error } => Type::Result {
            value: part(value),
            error: part(error),
        },
        other => other.clone(),
    }
}

/// Walk calls and constructions in a body, including static references
/// and the independently scoped bodies of anonymous functions.
pub fn walk_body_calls(body: &hir::Body, visit: &mut dyn FnMut(&hir::Expr)) {
    walk_nested_calls(&body.statements, &mut |value| {
        if called_or_referenced(value).is_some()
            || matches!(value.kind, hir::ExprKind::Construct { .. })
        {
            visit(value);
        }
    });
}

/// The callable reached by a call or a function reference.
pub fn called_or_referenced(expression: &Expr) -> Option<&Callee> {
    match &expression.kind {
        ExprKind::Call { callee, .. } => Some(callee),
        ExprKind::StaticCallable(callee) => Some(callee),
        _ => None,
    }
}

impl CheckedInstance {
    /// Visit calls and references in the final body, including nested functions.
    pub fn walk_calls(&self, visit: &mut dyn FnMut(&crate::hir::Expr)) {
        walk_body_calls(&self.body, visit);
    }

    /// [`CheckedInstance::walk_calls`], then the calls of its `expect`
    /// lines where it reads them (FN-20).
    pub fn walk_calls_with_lines(&self, visit: &mut dyn FnMut(&crate::hir::Expr)) {
        self.walk_calls(visit);
        if let Some(lines) = &self.expectations {
            walk_body_calls(&lines.as_body(), visit);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{AnswerKey, GenericArg, TypeKey, bounded_instance_key};
    use crate::hir::{PackKey, ReflectedInputs, TypePackArgument};
    use crate::limits::{Limit, Limits};
    use crate::types::{Argument, Constant, ConstantValue, Type};

    fn named(id: (usize, usize)) -> Option<String> {
        Some(format!("{id:?}"))
    }

    fn candidate(requirements: Vec<AnswerKey>) -> AnswerKey {
        AnswerKey::Candidate {
            operator: (1, 2),
            declaration: (1, 3),
            generics: vec![GenericArg::Type(TypeKey::Whole("i64".into()))],
            requirements,
        }
    }

    // GEN-13, GEN-16 (#1931). Check each step so a regression fails
    // before a deep chain can exhaust memory.
    #[test]
    fn forwarding_adds_a_constant_amount_of_answer_text() {
        let mut answer = candidate(vec![]);
        let leaf = answer.text_with(&named).unwrap().len();
        answer = candidate(vec![answer]);
        let step = answer.text_with(&named).unwrap().len() - leaf;
        for depth in 2..=30 {
            answer = candidate(vec![answer]);
            assert_eq!(answer.text_with(&named).unwrap().len(), leaf + depth * step);
            assert!(answer.is_whole());
        }
    }

    // GEN-17a (#5283): `scale, 0` of a function's own pack and of an input
    // with no name are given on with different keys, so they are two instances.
    #[test]
    fn instance_keys_tell_how_a_reflected_position_counts() {
        let key = |numbered_by_place: bool| {
            let real = || Type::Scalar(crate::Scalar::F64);
            let mut pack = TypePackArgument::positional(0, vec![real()]);
            pack.reflected = Some(ReflectedInputs {
                fixed: 1,
                prefix: vec![(Some(PackKey::Name("scale".to_string())), real())],
                numbered_by_place,
                forwarded: None,
            });
            bounded_instance_key(&Limits::DEFAULT, (0, 2), &[], &[pack], &[]).unwrap()
        };
        assert_eq!(key(true), key(true));
        assert_ne!(key(true), key(false));
    }

    // GEN-16: sibling answers and a candidate's own answers are distinct.
    #[test]
    fn nested_answers_keep_their_shape_and_require_whole_inputs() {
        let siblings = candidate(vec![candidate(vec![]), AnswerKey::Unread]);
        let nested = candidate(vec![candidate(vec![AnswerKey::Unread])]);
        assert_ne!(siblings.text_with(&named), nested.text_with(&named));
        assert!(nested.is_whole());
        let open = candidate(vec![candidate(vec![AnswerKey::Stated(0)])]);
        assert!(!open.is_whole());
        assert_eq!(open.text_with(&named), None);
    }

    /// GEN-13: the key is bounded by the limits that the program has, for an
    /// argument and for a type of a pack.
    #[test]
    fn a_program_gives_its_limits_to_the_key_of_an_instance() {
        let integer = || Type::Scalar(crate::Scalar::I64);
        let list = || Type::List {
            element: Box::new(integer()),
            size: None,
        };
        let admits = |limits: Limits, ty: Type| {
            let packs = [TypePackArgument::positional(0, vec![ty.clone()])];
            let generics = [Argument::Type(ty)];
            let program = crate::Program {
                limits,
                ..Default::default()
            };
            [
                bounded_instance_key(&program.limits, (0, 2), &generics, &[], &[]).is_some(),
                bounded_instance_key(&program.limits, (0, 2), &[], &packs, &[]).is_some(),
            ]
        };
        let flat = Limits::DEFAULT.with(Limit::TypeNesting, 1);
        assert_eq!(admits(flat, integer()), [true, true]);
        assert_eq!(admits(flat, list()), [false, false]);
        assert_eq!(admits(Limits::DEFAULT, list()), [true, true]);
        let short = Limits::DEFAULT.with(Limit::ArgumentText, 1);
        assert_eq!(admits(short, integer()), [false, false]);
    }

    /// TYPE-25.6 preserves selector identity. GEN-13 and UNIT-13 compare
    /// constant arguments by value across equivalent spellings.
    #[test]
    fn instance_keys_keep_selectors_and_compare_inner_arguments_by_value() {
        let key = |text: &str, selector: &str| {
            let tag = Type::Named {
                widths: None,
                name: "Tag".to_string(),
                module: 0,
                declaration: 1,
                arguments: vec![Argument::Constant(Constant {
                    text: text.to_string(),
                    value: ConstantValue::Int(2),
                })],
                kind: crate::types::NamedKind::Struct,
            };
            let argument = Type::Keyed(Box::new(tag), vec![selector.to_string()]);
            let arguments = [Argument::Type(argument)];
            bounded_instance_key(&Limits::DEFAULT, (0, 2), &arguments, &[], &[]).unwrap()
        };
        assert_eq!(key("2", ".id"), key("1 + 1", ".id"));
        assert_ne!(key("2", ".id"), key("2", "type"));
    }
}
