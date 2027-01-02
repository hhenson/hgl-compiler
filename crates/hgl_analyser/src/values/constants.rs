//! The values a body reads as compile-time constants: the value a module
//! constant is written with, the defaults of parameters and of fields, the
//! identity of an operator, a constant written where a generic value
//! parameter takes one, and the member an enum's constructor names (UNIT-8,
//! UNIT-13, GEN-8, GEN-9, TYPE-7).
//! Part of the typing pass ([`super`]); what a constant
//! comes to is worked out by [`crate::constant`].

use super::Written;
use super::inference::mentions;
use crate::body::terms::{Head, Operand, Predicate, Primitive, Term};
use crate::body::{OwnerId, Slot, Use, walk};
use crate::declared::same_type;
use crate::layout_queries::LayoutChecks;
use crate::substitution::Specialization;
use crate::values::operands::DeclarationOperands;
use crate::values::operands::SourceOperands;
use crate::values::written::OperandUses;
use easy_ext::ext;
use hgl_diagnostics::{Among, Category, Diagnostic, Diagnostics, Location};
use std::ops::Range;

use super::env::{Env, InstanceInputs};
use super::fit::{not_null, open, whole};
use super::forms::atomic_payload;
use super::modes::Modes;
use super::operands::{Read, SourceUse, ungrouped, written_generic_default};
use super::pack_lengths::{exact_tuple_length, resolved_tuple_position, tuple_element};
use super::{PackInputs, PackTypes, Typer};
use crate::constant::{
    ConstantLiterals, ConstantSubstitution, Constants, Fault, Refused, Scope, Typed,
};
use crate::declared::{names_parameter, substitute_within};
use crate::hir::{BinaryOperator, DefaultExpr, Expr, ExprKind, Form, Value, ValueCategory};
use crate::program::{Binding, Declaration, DeclarationKind, Program};
use crate::types::{
    Argument, Constant, ConstantValue, Detail, FieldRef, GenericKind, GenericParameter, NamedKind,
    Parameter, Scalar, Signature, Type,
};
use crate::{codes, error};

/// What an enum's construction names that the enum has none of (TYPE-7).
enum Missing {
    /// A member of this number.
    Number(i64),
    /// A member of this name.
    Name(String),
}

#[cfg(test)]
thread_local! {
    /// How many scopes were built to read a constant in, on this test thread.
    pub(crate) static SCOPES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// EXPR-7: lists and tuples both take an `i64` index.
pub(super) const INTEGER: &Type = &Type::Scalar(Scalar::I64);

/// The type of a constant bound at this location, including a pack key (GEN-17).
pub(super) fn bound_constant_type<'a>(
    program: &Program,
    at: Location,
    arguments: impl IntoIterator<Item = (Location, &'a Argument)>,
) -> Option<Type> {
    arguments.into_iter().find_map(|(binding, argument)| {
        if binding == at
            && let Argument::Constant(constant) = argument
        {
            crate::constant::given_type(program, &constant.value)
        } else {
            None
        }
    })
}

/// The type of the generic value parameter declared at `at`, one of
/// `generics`, with the arguments `given` in place (GEN-13).
fn given_value_type(
    generics: &[GenericParameter],
    given: &[(Location, &Argument)],
    at: Location,
) -> Option<Type> {
    match &generics.iter().find(|generic| generic.at == at)?.kind {
        GenericKind::Value(ty) => Some(substitute_within(ty, given)),
        _ => None,
    }
}

/// What `read` makes of the scope that an operand of a `requires`, written in
/// `file`, is read in: `given` stands for the declaration's `generics` and for
/// the keys that quantifiers bind. A key has the type of its value (GEN-10b,
/// GEN-17). The scope borrows a closure, so it is lent and not returned.
fn with_operand_scope<R>(
    file: hgl_source::FileId,
    generics: &[GenericParameter],
    given: &[(Location, &Argument)],
    (program, constants): (&Program, &Constants),
    read: impl FnOnce(&Scope) -> R,
) -> R {
    read(&Scope {
        program,
        file,
        parameter: &|at| {
            given_value_type(generics, given, at)
                .or_else(|| bound_constant_type(program, at, given.iter().copied()))
        },
        arguments: given,
        type_packs: &[],
        present: &[],
        constants,
    })
}

/// GEN-3: whether `operator`, `==` or `!=`, holds of two operands of the
/// `requires` of a declaration with these generic parameters, `given` in their
/// place ([`crate::constant::compares`]).
pub(super) fn related_operands(
    operator: BinaryOperator,
    (left, right): (&SourceUse, &SourceUse),
    generics: &[GenericParameter],
    given: &[(Location, &Argument)],
    constants: (&Program, &Constants),
) -> Option<bool> {
    with_operand_scope(left.at().file, generics, given, constants, |scope| {
        let (left, right) = ((left.owner, left.used), (right.owner, right.used));
        crate::constant::compares(operator, left, right, scope)
    })
}

/// Which literal tuple check [`requirement_tuple_index`] runs on a `requires`
/// expression (EXPR-7).
pub(super) enum TupleCheck<'k> {
    /// Check every literal tuple read written inside the condition.
    Condition,
    /// Check a single literal tuple read, binding quantifier keys from the
    /// lookup as each selected element is followed.
    Read(&'k dyn Fn(Location) -> Option<&'k [Argument]>),
}

/// EXPR-7: a known index in a `requires` expression `at` that is outside the
/// tuple written before it, with `given` in place of the declaration's generic
/// parameters and of any keys that `check` supplies.
pub(super) fn requirement_tuple_index(
    at: &SourceUse,
    generics: &[GenericParameter],
    given: &[(Location, &Argument)],
    constants: (&Program, &Constants),
    check: TupleCheck<'_>,
) -> Option<crate::constant::OutsideTuple> {
    with_operand_scope(at.at().file, generics, given, constants, |scope| {
        let used = (at.owner, at.used);
        match check {
            TupleCheck::Condition => crate::constant::outside_literal_tuple(used, scope),
            TupleCheck::Read(keys) => crate::constant::outside_literal_read(used, scope, keys),
        }
    })
}

/// EXPR-7: the rejection of an index at `at` that selects no element of a
/// tuple of `length` elements, `None` where a pack's length can vary.
pub(super) fn outside_tuple(at: Location, length: Option<u64>) -> hgl_diagnostics::Diagnostic {
    let why = match length {
        None => "the index must select an element for every admitted tuple-pack length; its element is not determined here".to_string(),
        // EXPR-8: no index selects an element of the empty
        // tuple; the range `0 to 0` would misdescribe it.
        Some(0) => "the empty tuple has no elements; no index selects one".to_string(),
        Some(len) => format!(
            "a tuple's index is a constant, here one of -{len} to {}: it selects the element's type",
            len - 1
        ),
    };
    error(Category::Type, codes::TUPLE_INDEX, at, why, "EXPR-7")
}

/// The report of a required constant at `at`, which `what` names, whose
/// evaluation fails (ERR-9).
fn failed_constant(at: Location, what: &str) -> hgl_diagnostics::Diagnostic {
    error(
        Category::Type,
        codes::CONSTANT_FAILURE,
        at,
        format!("evaluating {what} fails: {}", crate::constant::FAILURES),
        "ERR-9",
    )
}

/// The passes of a loop whose body needs them one by one.
pub(super) enum RangePasses {
    /// The value of the name in each.
    Known(Range<i64>),
    /// A bound names a generic value parameter, or the name of a loop whose
    /// passes are the instance's (GEN-7 I6).
    InInstance,
    /// More than are read one by one ([`crate::INSTANCES`]).
    TooMany,
}

/// True where `node` is a range, `a..<b`.
pub(super) fn is_range(node: &SourceUse) -> bool {
    matches!(
        ungrouped(node.clone()).term(),
        Term::Apply {
            head: Head::Primitive(Primitive::Range),
            ..
        }
    )
}

/// The constant `value` as the name of a pass is given it.
pub(super) fn integer(value: i64) -> Argument {
    Argument::Constant(Constant {
        text: value.to_string(),
        value: ConstantValue::Int(value),
    })
}

impl<'a> Typer<'a> {
    /// ERR-9: "Required constant failures reject where specified": reports
    /// `node`, a constant its place requires, where evaluating it fails.
    /// `what` names it. A module's constant that fails is reported where
    /// it is declared.
    pub(super) fn report_failed_constant(
        &mut self,
        node: Written<'_>,
        expected: &Type,
        at: Location,
        what: &str,
    ) {
        if self
            .typed_value(node, Some(expected))
            .is_ok_and(|constant| constant.evaluation_failed())
        {
            self.results.diagnostics.emit(failed_constant(at, what));
        }
    }

    /// [`Self::report_failed_constant`], where the constant may also be
    /// computed by calls of value functions (UNIT-13). Where a part that it
    /// evaluates names a generic value parameter, it is judged in each
    /// instance too (GEN-7l).
    pub(super) fn report_failed_computation(
        &mut self,
        node: Written<'_>,
        expected: &Type,
        at: Location,
        what: &str,
    ) {
        let expected = Some(expected).filter(|expected| whole(expected));
        let mut waiting = Vec::new();
        let failed = self.value_scope(node, |used, scope| {
            crate::constant::fails_in_part(used, expected, scope, &mut waiting)
        });
        if failed {
            self.results.diagnostics.emit(failed_constant(at, what));
        } else {
            waiting
                .iter()
                .any(|value| self.defer_value_check(value, node));
        }
    }

    // UNIT-8, ERR-9: the catalogue's proposed constant.failure row
    // covers parameter and field defaults as well as module constants.
    pub(super) fn report_failed_default(&mut self, at: Location, name: &str) {
        self.results.diagnostics.emit(error(
            Category::Type,
            codes::CONSTANT_FAILURE,
            at,
            format!("evaluating the default of `{name}` fails"),
            "UNIT-8",
        ));
    }

    /// A window of nullable values also accepts the delta of an arrival,
    /// including a published null (TIME-7, TYPE-11). A field's default
    /// is read as a parameter's is, so both are fitted here.
    pub(super) fn fit_default(
        &mut self,
        value: Expr,
        declared: &Type,
        expected: &Type,
        place: &str,
    ) -> Expr {
        if self.window_delta_default(declared, expected, &value.ty) {
            return value;
        }
        self.fit(value, expected, place)
    }

    /// UNIT-8, TYPE-11: use the same arrival alternative during candidate
    /// admission and when fitting the selected default.
    pub(super) fn window_delta_default(
        &self,
        declared: &Type,
        expected: &Type,
        actual: &Type,
    ) -> bool {
        let ty = declared.omission_removed();
        let Type::RollingWindow { value: arrival, .. } = ty else {
            return false;
        };
        let delta = Type::delta(ty.clone());
        delta != **arrival && !self.admits(expected, actual) && self.admits(&delta, actual)
    }

    /// A default reads no formal argument (UNIT-7): none is in scope.
    pub(super) fn leave_formals_out(&mut self) {
        self.flow.leave_locals_out();
    }

    /// Keep local IDs relative to this default alone (UNIT-7).
    pub(super) fn take_default(&mut self, value: Expr) -> DefaultExpr {
        DefaultExpr {
            value,
            locals: self.flow.take_default_locals(),
        }
    }

    /// What the compile-time constant `node`, written in `file`, reads
    /// as, with nothing yet held to its place's type
    /// (`crate::constant`). A generic value parameter of the declaration
    /// being read is held as that parameter, of its declared type, or as
    /// the argument the instance being read gives it (GEN-7).
    pub(super) fn typed_value(
        &self,
        node: Written<'_>,
        expected: Option<&Type>,
    ) -> Result<Typed, Fault> {
        self.value_scope(node, |used, scope| {
            crate::constant::typed(used, expected, scope)
                .map(|read| crate::constant::compared_in(read, scope))
        })
    }

    /// GEN-8, EXPR-9: a bare key in dictionary braces can look like
    /// a struct field. Keep the kind of a dependent slot while its
    /// key and value types are still open.
    pub(super) fn dependent_dictionary(
        &self,
        node: &SourceUse,
        pattern: &Type,
    ) -> Option<Result<Typed, Fault>> {
        if !matches!(crate::constant::non_null(pattern), Type::Dict { .. }) {
            return None;
        }
        let braces = node.ungrouped();
        braces
            .view()
            .keyed()
            .then(|| self.value_scope(braces.view(), crate::constant::computed_dictionary))
    }

    /// [`Self::typed_value`], with the value functions the constant calls
    /// evaluated (UNIT-13): what a call gives a generic value parameter may
    /// be written so (GEN-8c).
    pub(super) fn computed_value(
        &self,
        node: Written<'_>,
        expected: Option<&Type>,
    ) -> Result<Typed, Fault> {
        self.value_scope(node, |used, scope| {
            crate::constant::computed(used, expected, scope)
                .map(|read| crate::constant::compared_in(read, scope))
        })
    }

    /// [`Self::computed_value`] of `node` with its comparisons of constants as
    /// they are written, so that what fails in it can still be told (ERR-9).
    pub(super) fn uncompared_value(&self, node: Written<'_>) -> Result<Typed, Fault> {
        self.value_scope(node, |used, scope| {
            crate::constant::computed(used, None, scope)
        })
    }

    /// GEN-2d, CTRL-10: evaluate a conditional default or its guard with
    /// the supplied arguments in place, before selecting a branch.
    pub(super) fn computed_default_part(
        &self,
        node: &SourceUse,
        expected: Option<&Type>,
        given: &[(Location, &Argument)],
    ) -> Result<Typed, Fault> {
        self.value_scope(node.view(), |used, scope| {
            // A recursive call may bind the same parameter as the caller.
            let arguments: Vec<_> = given.iter().chain(scope.arguments).copied().collect();
            let scope = Scope {
                arguments: &arguments,
                ..*scope
            };
            self.in_default_scope(node.owner, &scope, |scope| {
                crate::constant::computed_default(used, expected, scope)
            })
        })
    }

    /// EXPR-9: warns of each set and dictionary that the constant `node`
    /// writes in brackets, read as a value of `expected`.
    pub(super) fn warn_constant_brackets(&mut self, node: Written<'_>, expected: Option<&Type>) {
        let found = self.value_scope(node, |used, scope| {
            crate::constant::bracket_warnings(used, expected, scope)
        });
        for warning in found {
            self.results.diagnostics.defer_warning(warning);
        }
    }

    /// Runs `read` on `node` in the scope a constant of the body being read
    /// has.
    fn value_scope<R>(
        &self,
        node: Written<'_>,
        read: impl FnOnce((OwnerId, Use), &Scope<'_>) -> R,
    ) -> R {
        // GEN-7: an instance read gives each generic value parameter its
        // argument. CTRL-16 and GEN-17: an active pass supplies its
        // field name or pack key.
        let arguments: Vec<_> = self
            .flow
            .field_passes()
            .iter()
            .chain(self.flow.bound())
            .chain(self.env.instance())
            .map(|(at, value)| (*at, value))
            .collect();
        self.in_constant_scope(node, &|at| self.value_parameter(at), &arguments, |scope| {
            read((node.owner, node.used), scope)
        })
    }

    /// TST-1: the value of `guard`, the condition of an `if` that the body
    /// evaluates. No declaration works it out, so it has the candidates that
    /// its own calls select, a test's among them.
    pub(super) fn guard_constant(&self, guard: &SourceUse) -> Result<ConstantValue, Fault> {
        let boolean = Type::Scalar(Scalar::Bool);
        let expected = Some(&boolean);
        let read = self.value_scope(guard.view(), |used, scope| {
            let scope = Scope {
                constants: &self.constants,
                ..*scope
            };
            crate::constant::typed(used, expected, &scope)
                .map(|read| crate::constant::compared_in(read, &scope))
        })?;
        crate::constant::fit(read, expected, self.env.program)
    }

    /// GEN-8c: both explicit arguments and resolved generic slots given
    /// by name or configuration take the same lexical evaluation path.
    /// FN-7, UNIT-13: a direct call in one is no composition.
    pub(super) fn read_generic_argument(&mut self, node: &SourceUse, expected: &Type) -> Expr {
        let skipped = if self.env.instance().is_empty() {
            None
        } else {
            let context = whole(expected).then_some(expected);
            let parts = self.value_scope(node.view(), |used, scope| {
                crate::constant::skipped_in_argument(used, context, scope)
            });
            (!parts.is_empty()).then(|| parts.into())
        };
        // TST-26: what a module writes for a generic value parameter "has the
        // value it has without the candidates of tests".
        self.as_written(|typer| {
            typer.with_position(Modes::SKIPPED, skipped, |typer| {
                typer.with_position(Modes::COMPILE_TIME, true, |typer| {
                    typer.read_source(node, Some(expected))
                })
            })
        })
    }

    /// GEN-7l, OPS-2: keep the guard of a computed key symbolic until
    /// the instance can select structural equality for a named argument.
    /// Reading the call with the name already substituted can lose the
    /// choice before that selection.
    pub(super) fn computed_instance_key(
        &self,
        node: Written<'_>,
        ty: &Type,
    ) -> Option<ConstantValue> {
        if self.env.instance().is_empty() || !whole(ty) {
            return None;
        }
        let read = self
            .in_constant_scope(node, &|at| self.value_parameter(at), &[], |scope| {
                crate::constant::computed((node.owner, node.used), Some(ty), scope)
            })
            .ok()?;
        // As in checked_value, a call that reads a zone without its
        // offset cannot supply a known key (LEX-12).
        if read.evaluation_failed()
            || !matches!(read.value, ConstantValue::Choice(_))
            || !read.value.names_one_of(&self.env.generic_locations())
            || self
                .constants_at(node)
                .reads_left_out(self.env.program, (node.owner, node.used))
        {
            return None;
        }
        let value = crate::constant::fit(read, Some(ty), self.env.program).ok()?;
        Some(self.substitute_given(value, node))
    }

    /// EXPR-9: emit each duplicate member or key revealed by folding struct
    /// constants, skipping any already reported at the same places.
    pub(super) fn emit_struct_repeats(&mut self, repeats: &[crate::constant::Repeated]) {
        for repeated in repeats {
            if !repeated.reported_in(self.results.diagnostics.as_slice(), repeated.again()) {
                self.results.diagnostics.emit(repeated.report_direct());
            }
        }
    }

    /// GEN-13, EXPR-9: folds struct constants inside `value` for a slot of type
    /// `expected`, returning the normalized value and any EXPR-9 repeats
    /// revealed by folding. Diagnostic emission belongs to the caller.
    pub(super) fn fold_struct_argument(
        &self,
        node: Written<'_>,
        value: ConstantValue,
        expected: Option<&Type>,
    ) -> (ConstantValue, Vec<crate::constant::Repeated>) {
        let Some(expected) = expected.filter(|_| crate::constant::holds_name(&value)) else {
            return (value, Vec::new());
        };
        let folded = self.value_scope(node, |_, scope| {
            crate::constant::fold_struct_argument(&value, expected, scope.program, scope.constants)
        });
        let normalized = if !folded.repeats.is_empty() {
            ConstantValue::Unknown
        } else {
            folded.value.unwrap_or(value)
        };
        (normalized, folded.repeats)
    }

    /// [`Self::fold_struct_argument`], also emitting any EXPR-9 duplicates
    /// revealed by folding.
    pub(super) fn normalize_struct_argument(
        &mut self,
        node: Written<'_>,
        value: ConstantValue,
        expected: Option<&Type>,
    ) -> ConstantValue {
        let (normalized, repeats) = self.fold_struct_argument(node, value, expected);
        self.emit_struct_repeats(&repeats);
        normalized
    }

    /// UNIT-13, EXPR-9: a struct constant that a parameter takes by default is
    /// the argument that the same constant written out is. Returns any repeated
    /// member or key revealed by folding for the caller to report.
    pub(super) fn normalize_default(
        &self,
        default: &SourceUse,
        constant: &mut Constant,
        expected: &Type,
    ) -> Vec<crate::constant::Repeated> {
        let value = std::mem::replace(&mut constant.value, ConstantValue::Unknown);
        let (normalized, repeats) =
            self.fold_struct_argument(default.view(), value, Some(expected));
        constant.value = normalized;
        repeats
    }

    /// [`Program::normalize_keys_with_repeats`], emitting any EXPR-9 duplicates
    /// revealed when specialization resolves a dependent struct slot.
    pub(super) fn normalize_keys_reporting(&mut self, ty: Type) -> Type {
        let mut repeats = Vec::new();
        let ty = self
            .env
            .program
            .normalize_keys_with_repeats(ty, &mut repeats);
        self.emit_struct_repeats(&repeats);
        ty
    }

    /// EXPR-9: reports any duplicate set members or dictionary keys revealed by
    /// folding struct constants inside `ty` once its dependent slots are known.
    pub(super) fn report_type_struct_repeats(&mut self, ty: &Type) {
        if self.env.program.struct_constants.is_none()
            || !ty.any_part(&|_| false, &|constant| {
                crate::constant::holds_name(&constant.value)
            })
        {
            return;
        }
        let mut repeats = Vec::new();
        let _ = self
            .env
            .program
            .normalize_keys_with_repeats(ty.clone(), &mut repeats);
        self.emit_struct_repeats(&repeats);
    }

    /// EXPR-9: reports any duplicate set members or dictionary keys revealed
    /// when a struct application supplies concrete types to a dependent value
    /// slot, directly or inside the struct's own dependent fields.
    pub(super) fn check_struct_argument_repeats(
        &mut self,
        struct_: (usize, usize),
        arguments: &[Argument],
        widths: Option<&[usize]>,
    ) {
        if self.env.program.struct_constants.is_none() || arguments.is_empty() {
            return;
        }
        let mut repeats = Vec::new();
        self.env
            .program
            .application_struct_repeats(struct_, arguments, widths, &mut repeats);
        if let Some(Detail::Struct(read)) =
            self.env.program.modules[struct_.0].details.get(struct_.1)
        {
            for member in &read.members {
                if names_parameter(&member.ty)
                    && member.ty.any_part(&|_| false, &|constant| {
                        crate::constant::holds_name(&constant.value)
                    })
                    && let Some(placed) = self
                        .env
                        .program
                        .checked_struct_type_in(read, arguments, widths, &member.ty)
                {
                    let _ = self
                        .env
                        .program
                        .normalize_keys_with_repeats(placed, &mut repeats);
                }
            }
        }
        self.emit_struct_repeats(&repeats);
    }

    /// EXPR-2, EXPR-9, GEN-7l: a call may have consumed a duplicate
    /// before discarding the argument. Prefer the specific report (ERR-9).
    pub(super) fn report_named_failure(
        &mut self,
        node: &SourceUse,
        expected: Option<&Type>,
        why: Refused,
        name: &str,
    ) {
        if matches!(why, Refused::Fails)
            && !self.env.instance().is_empty()
            && crate::constant::contains_braces(node.body(), node.used)
        {
            let before = self.results.diagnostics.len();
            self.read_generic_argument(node, expected.unwrap_or(&Type::Unknown));
            if self.results.diagnostics.len() != before {
                return;
            }
        }
        self.results.diagnostics.emit(why.report(node.at(), name));
    }

    /// Like [`Self::source_constant`], following value calls when needed for
    /// a named generic argument (GEN-8c).
    pub(super) fn computed_constant(
        &self,
        node: &SourceUse,
        expected: Option<&Type>,
    ) -> Result<ConstantValue, Fault> {
        match self.source_constant(node, expected) {
            Err(Fault::NotConstant) => {
                let expected = expected.filter(|expected| whole(expected));
                self.computed_value(node.view(), expected)
                    .and_then(|read| crate::constant::fit(read, expected, self.env.program))
            }
            read => read,
        }
    }

    /// GEN-8c.3, UNIT-13: follow calls for value checks. Written sizes
    /// and switch labels keep their ordinary reader.
    pub(super) fn checked_value(
        &self,
        node: Written<'_>,
        expected: Option<&Type>,
    ) -> Result<ConstantValue, Fault> {
        let expected = expected.filter(|expected| whole(expected));
        self.value_scope(node, |used, scope| {
            crate::constant::checked(used, expected, scope)
        })
    }

    /// GEN-2d, GEN-13: [`Self::typed_value`] of `default`, the default of
    /// one of `generics`, in the scope of the declaration that writes it.
    /// Each parameter it names stays itself, of the type that `given`, what
    /// the call resolved so far, makes of its declared one. Nothing of the
    /// caller is in scope, which can be an instance of the same declaration.
    pub(super) fn typed_default(
        &self,
        default: &SourceUse,
        expected: Option<&Type>,
        (generics, given): (&[GenericParameter], &[(Location, &Argument)]),
    ) -> Result<Typed, Fault> {
        let own: Vec<_> = generics.iter().map(|generic| generic.at).collect();
        let parameter = |at| match given_value_type(generics, given, at)? {
            // GEN-13b: one written without a type is of its argument's.
            Type::Unknown | Type::Hole => {
                bound_constant_type(self.env.program, at, given.iter().copied())
            }
            // The call has yet to say what a part of the type is.
            ty if !whole(&ty) || mentions(&ty, &own) => None,
            // ERR-12: the typing pass selects an operator that reads a `T?`.
            Type::Nullable(_) if default.has_value_operator() => None,
            ty => Some(ty),
        };
        // ERR-12: each name of a `T?` is read for its own place, unless the
        // call gives it a null.
        let null = |at: &Location| {
            given.iter().any(|(given, argument)| {
                given == at
                    && matches!(argument, Argument::Constant(constant)
                        if matches!(constant.value, ConstantValue::Null))
            })
        };
        let present: Vec<_> = own.iter().copied().filter(|at| !null(at)).collect();
        self.in_constant_scope(default.view(), &parameter, &[], |scope| {
            let scope = Scope {
                present: &present,
                ..*scope
            };
            self.in_default_scope(default.owner, &scope, |scope| {
                crate::constant::typed((default.owner, default.used), expected, scope)
            })
        })
    }

    /// [`Self::typed_value`] as the declaration writes it: a generic
    /// value parameter stays itself, and the caller substitutes what its
    /// instance gives it.
    pub(super) fn typed_written_value(
        &self,
        node: Written<'_>,
        expected: Option<&Type>,
    ) -> Result<Typed, Fault> {
        let arguments: Vec<_> = self
            .flow
            .field_passes()
            .iter()
            .chain(self.flow.bound())
            .map(|(at, value)| (*at, value))
            .collect();
        self.typed_in_scope(node, expected, &|at| self.value_parameter(at), &arguments)
    }

    /// GEN-13b, GEN-7a: the types a generic value parameter written
    /// without one, the `N` of `f<N>`, can be of where the body is read:
    /// that of the constant an instance gives it, or else those the
    /// `requires` states. Empty where nothing says.
    pub(super) fn untyped_parameter_types(&self, at: Location) -> Vec<Type> {
        let mut given = self.env.instance().iter();
        if let Some((_, given)) = given.find(|(declared, _)| *declared == at) {
            return match given {
                Argument::Constant(given) => {
                    crate::constant::given_type(self.env.program, &given.value)
                        .into_iter()
                        .collect()
                }
                // GEN-13b: an operator trial can supply only the type.
                Argument::Type(ty) if self.modes.trying_member() => vec![ty.clone()],
                Argument::Type(_) | Argument::NoResult => Vec::new(),
            };
        }
        let mut generics = self.env.signature.generics.iter();
        generics
            .find(|generic| generic.at == at)
            .and_then(|generic| generic.stated_types.clone())
            .unwrap_or_default()
    }

    /// GEN-13a, GEN-7a: whether nothing in the signature says what
    /// `generic`, a parameter written without a type, is a value of. That
    /// it is a value may still be known, from a default that reads it.
    pub(super) fn nothing_types(&self, generic: &GenericParameter) -> bool {
        if generic.kind != GenericKind::Value(Type::Unknown) {
            return generic.kind == GenericKind::Plain;
        }
        // As written: a list's size `N + 1` is not worked out in the type.
        let owner = self.env.declaration.typing_owner();
        let body = self.env.tree().owner(owner);
        let written = &body.declaration;
        let types = (written.configuration.iter().chain(&written.parameters))
            .filter_map(|parameter| parameter.annotation)
            .chain(body.root(Slot::Result))
            .chain(body.root(Slot::Requires));
        !types
            .flat_map(|used| walk::references(body, used))
            .any(|used| {
                matches!(
                    self.env.program.binding_of(owner, used),
                    Some(Binding::Local { at, .. }) if *at == generic.at
                )
            })
    }

    /// TYPE-11: the value parameter's declared type before applying requirements.
    pub(super) fn declared_parameter_type(&self, at: Location) -> Option<Type> {
        self.env
            .signature
            .generics
            .iter()
            .find_map(|generic| match &generic.kind {
                GenericKind::Value(ty) if generic.at == at => Some(ty.clone()),
                _ => None,
            })
    }

    /// The type of a generic value parameter, or of a loop's name whose
    /// passes an instance has, by where it is declared (GEN-7j, CTRL-16).
    pub(super) fn value_parameter(&self, at: Location) -> Option<Type> {
        self.env
            .signature
            .generics
            .iter()
            .find(|generic| generic.at == at)
            .and_then(|generic| match &generic.kind {
                // GEN-13b: one written without a type is of the type its
                // argument, or the `requires`, gives it.
                GenericKind::Value(Type::Unknown | Type::Hole) if !generic.inferred_list_size => {
                    match self.untyped_parameter_types(at).as_slice() {
                        [ty] => Some(ty.clone()),
                        _ => Some(Type::Unknown),
                    }
                }
                GenericKind::Value(ty) => Some(ty.clone()),
                _ => None,
            })
            .or_else(|| {
                self.pending_field_names()
                    .any(|declared| declared == at)
                    .then_some(Type::Scalar(Scalar::Str))
            })
            .or_else(|| {
                let arguments = self.flow.bound().iter().map(|(at, value)| (*at, value));
                bound_constant_type(self.env.program, at, arguments)
            })
            .or_else(|| {
                self.pending_range_names()
                    .any(|declared| declared == at)
                    .then(|| INTEGER.clone())
            })
    }

    /// The names that an instance's passes will supply: those of a struct's
    /// fields and those of a range (CTRL-16, GEN-7j).
    pub(super) fn pending_pass_names(&self) -> impl Iterator<Item = Location> + '_ {
        self.pending_field_names().chain(self.pending_range_names())
    }

    /// The names of the ranges that an instance's arguments will bound.
    fn pending_range_names(&self) -> impl Iterator<Item = Location> + '_ {
        self.flow
            .pending_ranges()
            .iter()
            .map(|&name| self.flow.locals()[name].at)
    }

    /// The field names that an instance's struct layout will supply (CTRL-16).
    pub(super) fn pending_field_names(&self) -> impl Iterator<Item = Location> + '_ {
        self.flow
            .fields()
            .iter()
            .map(|field| self.flow.locals()[field.name].at)
    }

    pub(super) fn typed_in_scope(
        &self,
        node: Written<'_>,
        expected: Option<&Type>,
        parameter: &dyn Fn(Location) -> Option<Type>,
        arguments: &[(Location, &Argument)],
    ) -> Result<Typed, Fault> {
        self.in_constant_scope(node, parameter, arguments, |scope| {
            crate::constant::typed((node.owner, node.used), expected, scope)
        })
    }

    /// GEN-2d.8, TST-1: runs `read` in `scope`, where it reads a default that
    /// the declaration at `owner` writes for a generic parameter. The default of
    /// a struct is read with the candidates that its declaration sees, whoever
    /// constructs one.
    fn in_default_scope<R>(
        &self,
        owner: OwnerId,
        scope: &Scope<'_>,
        read: impl FnOnce(&Scope<'_>) -> R,
    ) -> R {
        let apart = self.constants.of_default(self.env.program, owner);
        read(&Scope {
            constants: apart.as_ref().unwrap_or(scope.constants),
            ..*scope
        })
    }

    /// [`Self::typed_value`] of `default`, which a declaration writes for a
    /// generic parameter ([`Self::in_default_scope`]).
    pub(super) fn typed_own_default(
        &self,
        default: &SourceUse,
        expected: Option<&Type>,
    ) -> Result<Typed, Fault> {
        self.value_scope(default.view(), |used, scope| {
            self.in_default_scope(default.owner, scope, |scope| {
                crate::constant::typed(used, expected, scope)
                    .map(|read| crate::constant::compared_in(read, scope))
            })
        })
    }

    /// Runs `read` in the scope of a constant written in the file of `node`,
    /// with the types and the arguments of the parameters it may name.
    fn in_constant_scope<R>(
        &self,
        node: Written<'_>,
        parameter: &dyn Fn(Location) -> Option<Type>,
        arguments: &[(Location, &Argument)],
        read: impl FnOnce(&Scope<'_>) -> R,
    ) -> R {
        #[cfg(test)]
        SCOPES.set(SCOPES.get() + 1);
        read(&Scope {
            program: self.env.program,
            file: node.at().file,
            parameter,
            arguments,
            type_packs: &[],
            present: &[],
            constants: self.constants_at(node),
        })
    }

    /// TST-1, TST-26: what works out the constant written at `node`. Where a
    /// test calls a function of a module, the body is read in the tests' view,
    /// and the constants that the module writes, a default that the call leaves
    /// out among them, keep their own. GEN-3: a `requires` is judged for the
    /// call, with the candidates that the call sees.
    pub(super) fn constants_at(&self, node: Written<'_>) -> &Constants {
        let of_writer = self.constants.of_writer(self.env.program, node.owner);
        let required = || node.body().parents.root(node.used.term) == Some(Slot::Requires);
        if std::ptr::eq(of_writer, &self.constants) || required() {
            &self.constants
        } else {
            of_writer
        }
    }

    /// [`Typer::constants_at`] what the body or the signature being read
    /// writes, where only its value is at hand.
    pub(super) fn own_constants(&self) -> &Constants {
        match self.env.declaration.owner {
            Some(owner) => self.constants.of_writer(self.env.program, owner),
            None => &self.constants,
        }
    }

    /// Runs `read`, which types a constant that the declaration being read
    /// writes, with the candidates that the declaration sees (TST-1, TST-26).
    pub(super) fn as_written<R>(&mut self, read: impl FnOnce(&mut Self) -> R) -> R {
        let env = &self.env;
        let outer = env.test_candidates;
        let view =
            crate::TestCandidateScope::of_writer(env.program, outer, env.module, env.declaration);
        if view == outer {
            return read(self);
        }
        // `make_mut` copies the scope where a reading still holds it.
        std::rc::Rc::make_mut(&mut self.env).test_candidates = view;
        let given = read(self);
        std::rc::Rc::make_mut(&mut self.env).test_candidates = outer;
        given
    }

    /// UNIT-8: a field initializer uses the declaring struct's value
    /// parameters, including arguments forwarded through a base type.
    pub(super) fn typed_field_initializer(
        &self,
        node: Written<'_>,
        expected: &Type,
        generics: &[GenericParameter],
        arguments: &[(Location, &Argument)],
    ) -> Result<Typed, Fault> {
        let parameter = |at| {
            let generic = generics.iter().find(|generic| generic.at == at)?;
            match &generic.kind {
                GenericKind::Value(ty) => Some(ty.clone()),
                _ => None,
            }
        };
        self.typed_in_scope(node, Some(expected), &parameter, arguments)
    }

    /// UNIT-8: a generic argument can make an omitted default's evaluation
    /// fail, including an operand that a short-circuiting guard now reaches.
    pub(super) fn check_default_evaluation(
        &mut self,
        source: Option<Written<'_>>,
        at: Location,
        parameter: &Parameter,
        arguments: &[Argument],
    ) {
        let site = source.map(|node| node.ungrouped().site());
        let Some(written) = self
            .carried_site(site)
            .and_then(|site| self.env.program.at_site(site))
        else {
            return;
        };
        let generics = &self.env.signature.generics;
        let map: Vec<_> = generics
            .iter()
            .map(|generic| generic.at)
            .zip(arguments)
            .collect();
        let generic_type = |at| given_value_type(generics, &map, at);
        let expected = parameter_default_type(&parameter.ty, written.null());
        if self
            .typed_in_scope(written, Some(expected), &generic_type, &map)
            .is_ok_and(|constant| constant.evaluation_failed())
        {
            self.report_failed_default(at, &parameter.name);
        }
    }

    /// What the compile-time constant `node`, written in `file`, comes
    /// to as a value of `expected`, the type its place expects (EXPR-5).
    pub(super) fn read_value(
        &self,
        node: Written<'_>,
        expected: Option<&Type>,
    ) -> Result<ConstantValue, Fault> {
        let expected = expected.filter(|expected| whole(expected));
        self.typed_value(node, expected)
            .and_then(|read| crate::constant::fit(read, expected, self.env.program))
    }

    /// GEN-8, GEN-13a: what `node` comes to as a value of `expected`, a type
    /// that an open `_` can leave unknown in part: the rest of it is checked.
    /// The value functions that it calls are evaluated (UNIT-13).
    pub(super) fn read_in_open_type(
        &self,
        node: Written<'_>,
        expected: &Type,
    ) -> Result<ConstantValue, Fault> {
        let fitted = |read| crate::constant::fit(read, Some(expected), self.env.program);
        match self.typed_value(node, Some(expected)).and_then(fitted) {
            Err(Fault::NotConstant) => self.computed_value(node, Some(expected)).and_then(fitted),
            read => read,
        }
    }

    /// The type of the constant `node` with no type expected of it, where it
    /// says one: `null` does not.
    pub(super) fn own_constant_type(&self, node: Written<'_>) -> Option<Type> {
        let read = match self.typed_value(node, None) {
            Err(Fault::NotConstant) => self.computed_value(node, None),
            read => read,
        };
        read.ok()?.ty().cloned()
    }

    /// [`Self::checked_value`] of a place that takes a T and no null: a
    /// constant of a `T?` is read there as the T it holds, and one that
    /// holds none comes to [`ConstantValue::Null`], for which that read
    /// fails (ERR-12).
    pub(super) fn read_present(
        &self,
        node: Written<'_>,
        expected: &Type,
    ) -> Result<ConstantValue, Fault> {
        match self.checked_value(node, Some(expected)) {
            Err(Fault::Mismatch(found)) if !matches!(expected, Type::Nullable(_)) => self
                .checked_value(node, Some(&Type::Nullable(Box::new(expected.clone()))))
                .map_err(|_| Fault::Mismatch(found)),
            read => read,
        }
    }

    /// GEN-3, GEN-17b: a computed operand such as `M + 1` uses the
    /// callee's arguments both when bounding pack lengths and on each pass.
    pub(super) fn requirement_constant(
        &self,
        node: &SourceUse,
        expected: Option<&Type>,
        generics: &[GenericParameter],
        given: &[(Location, &Argument)],
    ) -> Option<ConstantValue> {
        if !node
            .generic_reads(self.env.program)
            .any(|at| generics.iter().any(|parameter| parameter.at == at))
        {
            return self.source_constant(node, expected).ok();
        }
        let parameter = |at| given_value_type(generics, given, at);
        self.in_constant_scope(node.view(), &parameter, given, |scope| {
            crate::constant::read((node.owner, node.used), expected, scope).ok()
        })
    }

    /// A constant argument is read in its own file.
    pub(super) fn source_constant(
        &self,
        node: &SourceUse,
        expected: Option<&Type>,
    ) -> Result<ConstantValue, Fault> {
        self.read_value(node.view(), expected)
    }

    /// GEN-7 (I8): a rule that rejects a constant for its value has read
    /// `value` at `node`. Where that names a generic value parameter of
    /// the declaration, the rule is not judged here (GEN-7a, condition 2)
    /// and is left to each instance, which reads the body again with the
    /// argument in place. True where it is left so.
    pub(super) fn defer_value_check(&self, value: &ConstantValue, node: Written<'_>) -> bool {
        let deferred = self.left_to_instances(value);
        if deferred {
            self.env.program.defer_to_instances(
                self.env.declaration.typing_owner(),
                (node.owner, node.used),
                crate::obligations::Entry::ValueCheck,
                node.at(),
            );
        }
        deferred
    }

    /// The constant expression `node` comes to, as
    /// [`Typer::read_constant`] reads it, with what the instance being
    /// read gives each generic value parameter of the declaration in
    /// place ([`super::Env::instance`]), and what the declaration's `requires`
    /// binds one to ([`Typer::bound`]): `mode: M` in an instance for `M =
    /// .medium` is `.medium`, and under `requires M == .slow` is `.slow`.
    pub(super) fn given_constant(
        &self,
        node: &SourceUse,
        expected: Option<&Type>,
    ) -> Result<ConstantValue, Fault> {
        // GEN-8c: use the same call-aware reading as option admission.
        let read = self.computed_constant(node, expected)?;
        Ok(self.substitute_given(read, node.view()))
    }

    /// GEN-7: resolve forwarded sizes in both ordinary and computed bounds.
    /// `read` is what the constant at `node` came to.
    fn substitute_given(&self, read: ConstantValue, node: Written<'_>) -> ConstantValue {
        if self.env.instance().is_empty() && self.flow.bound().is_empty() {
            return read;
        }
        let map: Vec<(Location, &Argument)> = (self.env.instance().iter())
            .chain(self.flow.bound())
            .map(|(declared, given)| (*declared, given))
            .collect();
        let read = crate::substitution::operand_types_placed(read, &map);
        let placed = read.substituted(&|at| {
            map.iter()
                .find(|(declared, _)| *declared == at)
                .and_then(|(_, given)| match given {
                    Argument::Constant(given) => Some(given.value.clone()),
                    Argument::Type(_) | Argument::NoResult => None,
                })
        });
        let program = self.env.program;
        // The pipeline installs the selector, which a higher layer defines.
        match program.comparisons.compare {
            Some(select) => {
                crate::constant::scalars_compared(placed, program, self.constants_at(node), select)
            }
            None => placed,
        }
    }

    /// EXPR-16, EXPR-17, CTRL-16: sizing and unrolling use the same bounds.
    pub(super) fn range_bound(&self, domain: &SourceUse, slot: Operand) -> Option<ConstantValue> {
        let bound = domain.operand(slot)?;
        let read = self.checked_value(bound.view(), Some(INTEGER)).ok()?;
        Some(self.substitute_given(read, bound.view()))
    }

    /// The passes of a loop over the range `domain`, both of whose bounds are
    /// compile-time constants (EXPR-16, GEN-8c). `None` where this compiler
    /// does not work a bound out.
    pub(super) fn range_bounds(&self, domain: &SourceUse) -> Option<RangePasses> {
        let domain = ungrouped(domain.clone());
        let bound = |slot| self.range_bound(&domain, slot);
        self.passes_between(&bound(Operand::Lower)?, &bound(Operand::Upper)?)
    }

    /// The passes of a range from `lower` up to `upper`.
    fn passes_between(&self, lower: &ConstantValue, upper: &ConstantValue) -> Option<RangePasses> {
        match (lower, upper) {
            (ConstantValue::Int(lower), ConstantValue::Int(upper)) => {
                Some(RangePasses::Known(*lower..(*upper).max(*lower)))
            }
            _ if self.left_to_instances(lower) || self.left_to_instances(upper) => {
                Some(RangePasses::InInstance)
            }
            _ => None,
        }
    }

    /// EXPR-16, GEN-8c: the value of the bound `slot` of the range `domain`,
    /// which was read as `read`. Sizing, unrolling and the kind of the range
    /// all ask here.
    ///
    /// The constant reader has the value where core has the operators. Any
    /// other operator or function is run as the typed bound selects it: GEN-8c
    /// admits one whoever declares it.
    pub(super) fn bound_value(
        &self,
        domain: &SourceUse,
        slot: Operand,
        read: &Expr,
    ) -> Option<ConstantValue> {
        let folded = if self.answered_by_core(read) {
            self.range_bound(domain, slot)
                .filter(crate::constant::worked_out)
        } else {
            None
        };
        folded.or_else(|| {
            let node = domain.operand(slot)?;
            self.names_constants(node.view())
                .then(|| self.evaluated_bound(read))?
        })
    }

    /// Whether `written` names no local and no `const` parameter. The name of
    /// a pass over a constant range is itself a constant (CTRL-16). An instance
    /// can hold a `const` parameter's value in place of its name, so the names
    /// are those written.
    pub(super) fn names_constants(&self, written: Written<'_>) -> bool {
        walk::references(written.body(), written.used)
            .filter_map(|name| self.local_use(written.to(name)))
            .all(|local| self.flow.unrolled_range_bindings().contains(&local))
    }

    /// CTRL-16, EXPR-16, GEN-8c: whether `written` is a compile-time `i64`
    /// constant expression when every enclosing constant range's name is
    /// treated as an `i64` parameter. Covers bounds of a nested range whose
    /// outer constant range was not unrolled (too long, awaiting an instance,
    /// or kept as a single loop).
    pub(super) fn constant_range_bound(&self, written: Written<'_>) -> bool {
        if self.flow.unrolled_range_bindings().is_empty() {
            return false;
        }
        let parameter = |at| {
            self.value_parameter(at).or_else(|| {
                self.flow
                    .unrolled_range_bindings()
                    .iter()
                    .any(|&local| self.flow.locals()[local].at == at)
                    .then(|| INTEGER.clone())
            })
        };
        let arguments: Vec<_> = self
            .flow
            .field_passes()
            .iter()
            .chain(self.flow.bound())
            .chain(self.env.instance())
            .map(|(at, value)| (*at, value))
            .collect();
        self.in_constant_scope(written, &parameter, &arguments, |scope| {
            crate::constant::checked((written.owner, written.used), Some(INTEGER), scope)
        })
        .is_ok_and(|value| crate::constant::worked_out(&value))
    }

    /// The value of a bound that the constant reader does not work out, run
    /// with the bodies its calls select. What an instance or a pass gives a
    /// name is no part of where it is written, so only a value read outside
    /// both is kept for the next question.
    fn evaluated_bound(&self, read: &Expr) -> Option<ConstantValue> {
        let program = self.env.program;
        let evaluate = program.comparisons.evaluate?;
        let mut called = false;
        read.walk(&mut |part| {
            called |= matches!(
                part.kind,
                ExprKind::Call { .. } | ExprKind::Construct { .. }
            );
        });
        if !called {
            return None;
        }
        if self.env.instance().is_empty() && self.flow.range_counts().is_empty() {
            let at = (read.at, self.env.test_candidates);
            program
                .comparisons
                .evaluate_once(at, || evaluate(program, read))
        } else {
            evaluate(program, read)
        }
    }

    /// [`Typer::range_bounds`] of `domain`, read as `sequence`, with the
    /// bounds that the program's own code gives too.
    pub(super) fn passes_over(&self, domain: &SourceUse, sequence: &Expr) -> Option<RangePasses> {
        if self.bounds_answered_by_core(sequence)
            && let Some(passes) = self.range_bounds(domain)
        {
            return Some(passes);
        }
        let ExprKind::Range { lower, upper } = &sequence.kind else {
            return None;
        };
        let domain = ungrouped(domain.clone());
        let lower = self.bound_value(&domain, Operand::Lower, lower)?;
        let upper = self.bound_value(&domain, Operand::Upper, upper)?;
        self.passes_between(&lower, &upper)
    }

    /// True where `value` names a generic argument or a loop's name
    /// that the instance still has to supply (GEN-7j, CTRL-16).
    pub(super) fn left_to_instances(&self, value: &ConstantValue) -> bool {
        let given = self.env.instance();
        let own: Vec<Location> = self
            .env
            .generic_locations()
            .into_iter()
            .filter(|at| !given.iter().any(|(declared, _)| declared == at))
            .chain(self.pending_pass_names())
            .collect();
        value.names_one_of(&own)
    }

    /// Read a public operator default in its definition scope, with the
    /// types and values the reference gives its generic parameters (GEN-8).
    /// Each parameter keeps its own type while the candidate provides the
    /// expected type of the default expression (EXPR-5).
    pub(super) fn instance_default_value(
        &self,
        select: crate::constant::CompareConstants,
        node: Written<'_>,
        expected: &Type,
        (generics, arguments): (&[GenericParameter], &[Argument]),
    ) -> Result<ConstantValue, Fault> {
        self.instance_value_with_keys(select, node, expected, (generics, arguments), &[])
    }

    /// GEN-10b, GEN-17b: evaluate an equality operand with the current
    /// witness in scope at the location of the quantifier's binder.
    /// OPS-2: the caller supplies equality selection for comparisons that settle here.
    pub(super) fn instance_value_with_keys(
        &self,
        select: crate::constant::CompareConstants,
        node: Written<'_>,
        expected: &Type,
        (generics, arguments): (&[GenericParameter], &[Argument]),
        keys: &[(Location, &Argument)],
    ) -> Result<ConstantValue, Fault> {
        let map: Vec<_> = generics
            .iter()
            .map(|generic| generic.at)
            .zip(arguments)
            .collect();
        let parameter = |at| {
            given_value_type(generics, &map, at).or_else(|| {
                let (_, Argument::Constant(key)) = keys.iter().find(|(key, _)| *key == at)? else {
                    return None;
                };
                crate::constant::given_type(self.env.program, &key.value)
            })
        };
        let expected = whole(expected).then_some(expected);
        let read = self.typed_in_scope(node, expected, &parameter, keys)?;
        let value = crate::constant::fit(read, expected, self.env.program)?;
        // GEN-8, TYPE-18: place arguments inside type descriptors too.
        Ok(self.env.program.specialize_constant(
            Some(select),
            self.constants_at(node),
            &value,
            &map,
        ))
    }

    /// The constant the default of `generic`, a generic value parameter
    /// of `declaration`, comes to (GEN-2), read as a value of the
    /// parameter's type where that is known, in the file the default is
    /// written in. A default that is not of that type is reported where
    /// it is declared (`signatures`).
    pub(super) fn default_constant(
        &self,
        declaration: &Declaration,
        generic: &GenericParameter,
    ) -> Option<Constant> {
        let default = written_generic_default(self.env.program, declaration, generic)?;

        let expected = match &generic.kind {
            GenericKind::Value(ty) if !names_parameter(ty) => Some(ty),
            _ => None,
        };
        // GEN-2d: nothing that the caller is given is in the default's scope.
        let expected = expected.filter(|expected| whole(expected));
        let fit = |read| crate::constant::fit(read, expected, self.env.program);
        let read = self.in_constant_scope(default, &|_| None, &[], |scope| {
            self.in_default_scope(default.owner, scope, |scope| {
                crate::constant::typed((default.owner, default.used), expected, scope)
            })
        });
        let value = match read {
            Err(Fault::NotConstant) if declaration.kind == DeclarationKind::Struct => self
                .computed_struct_default(declaration, default, expected)
                .and_then(fit)
                .ok()
                .filter(crate::constant::worked_out),
            read => read.and_then(fit).ok(),
        }
        .unwrap_or(ConstantValue::Unknown);
        Some(Constant {
            text: default.text().trim().to_owned(),
            value,
        })
    }

    /// GEN-2d.8: what `default` of the struct `declaration` comes to where a
    /// value function computes it. A type that leaves the argument out has the
    /// candidates that the declaration sees, and a construction has the same
    /// value: a test's own candidates do not change it (TST-1).
    fn computed_struct_default(
        &self,
        declaration: &Declaration,
        default: Written<'_>,
        expected: Option<&Type>,
    ) -> Result<Typed, Fault> {
        let program = self.env.program;
        let module = program.module_of(default.owner).ok_or(Fault::NotConstant)?;
        let constants = Constants::default();
        constants.see(crate::TestCandidateScope::of(
            program,
            module,
            declaration.test_only,
        ));
        let scope = Scope {
            program,
            file: default.at().file,
            parameter: &|_| None,
            arguments: &[],
            type_packs: &[],
            present: &[],
            constants: &constants,
        };
        crate::constant::computed((default.owner, default.used), expected, &scope)
    }

    /// EXPR-9: whether `sole`, the expression alone in a block
    /// ([`crate::brackets::one_member`]), is a constant of the type `member`
    /// ([`crate::constant::constant_member`]).
    pub(super) fn constant_member(&self, sole: Written<'_>, member: &Type) -> bool {
        let member = Some(member).filter(|member| whole(member));
        self.value_scope(sole, |_, scope| {
            crate::constant::constant_member(sole, member, scope)
        })
    }

    /// Why the constant read as `read` at `node` is no compile-time constant this
    /// pass has the value of, for a report: GEN-8, "The value a call
    /// gives a generic value parameter is a compile-time constant ... Any
    /// other rejects." It was read for a place of type `expected`. `None`
    /// where it is one, or where what is wrong has been reported.
    pub(super) fn not_constant(
        &self,
        read: &Result<ConstantValue, Fault>,
        node: Written<'_>,
        expected: Option<&Type>,
    ) -> Option<Refused> {
        // EXPR-9: only where a comma would make the block a constant set of
        // `expected`. Evaluated for a refusal alone: it can follow calls.
        let block = || {
            expected
                .and_then(|expected| crate::brackets::one_member(node, expected))
                .filter(|(sole, member)| self.constant_member(*sole, member))
                .map(|_| Refused::NoConstant(crate::brackets::BLOCK_FOR_A_SET))
        };
        match read {
            Err(Fault::NotConstant) => Some(block().unwrap_or(Refused::NoConstant(
                "the compiler does not know its value here",
            ))),
            Ok(value)
                if !crate::constant::worked_out(value)
                    || crate::constant::unsettled_comparison(
                        value,
                        self.env.program,
                        self.constants_at(node),
                    ) =>
            {
                let expected = expected.filter(|expected| whole(expected));
                let failed = self
                    .typed_value(node, expected)
                    .or_else(|_| self.computed_value(node, expected))
                    .is_ok_and(|read| read.evaluation_failed());
                if !failed && let Some(block) = block() {
                    return Some(block);
                }
                let used = (node.owner, node.used);
                Some(Refused::unvalued(
                    self.env.program,
                    used,
                    failed,
                    self.constants_at(node),
                ))
            }
            _ => None,
        }
    }
}

/// EXPR-9, CTRL-10: gives the report of each of `blocks` the reason that names the
/// comma, where that makes the block a constant set. Asked with the candidates
/// that the block's owner sees (TST-1), once they are typed (GEN-5). A block whose
/// report the reader took back has none to change. Gives the amendments due to
/// reports still deferred to a CTRL-16 branch, which its caller applies to the
/// program.
pub(crate) fn hint_set_blocks(
    program: &Program,
    blocks: &[crate::read::SetBlock],
    diagnostics: &mut Diagnostics,
) -> Vec<(crate::body::Site, Diagnostic, String)> {
    let mut deferred = Vec::new();
    for block in blocks {
        let in_sink =
            (diagnostics.index_of(block.report)).or_else(|| diagnostics.position(&block.told));
        let in_branch = block
            .branch
            .filter(|&site| program.has_pack_branch_report(site, &block.told));
        if in_sink.is_none() && in_branch.is_none() {
            continue;
        }
        let at = block.told.primary;
        if !whole(&block.member) || names_parameter(&block.member) {
            continue;
        }
        let set = Type::Set(Box::new(block.member.clone()));
        let node = program.operand_use(block.owner, block.used);
        let (Some((sole, member)), Some(module)) = (
            crate::brackets::one_member(node, &set),
            program.module_of(block.owner),
        ) else {
            continue;
        };
        let constants = Constants::default();
        constants.see(super::type_queries::owner_view(
            program,
            module,
            block.owner,
        ));
        let parameter = |at: Location| {
            let found = (block.parameters.iter()).find(|(declared, _)| *declared == at);
            found.map(|(_, ty)| ty.clone())
        };
        let scope = Scope {
            program,
            file: at.file,
            parameter: &parameter,
            arguments: &[],
            type_packs: &[],
            present: &[],
            constants: &constants,
        };
        if crate::constant::constant_member(sole, Some(member), &scope) {
            let hint = Refused::NoConstant(crate::brackets::BLOCK_FOR_A_SET);
            let message = hint.report(at, &block.place).message;
            if let Some(site) = in_branch {
                deferred.push((site, block.told.clone(), message.clone()));
            }
            if let Some(index) = in_sink {
                diagnostics.amend(index, |mut report| {
                    report.message = message;
                    report
                });
            }
        }
    }
    deferred
}

/// The default of a struct's field, in the scope that [`with_field_default`]
/// reads it in.
pub(super) struct FieldScope<'a> {
    /// The default as it is written.
    initialized: Written<'a>,
    /// The field.
    member: &'a crate::types::Field,
    /// The struct's generic parameters.
    generics: &'a [GenericParameter],
    /// What each of them but a pack is given.
    map: &'a [(Location, &'a Argument)],
}

/// TYPE-5 and UNIT-7: reads with the typer of the default of `field`, in its
/// struct's lexical scope and with `arguments` in place. `None` where the
/// struct writes no default.
pub(super) fn with_field_default<R>(
    program: &Program,
    field: FieldRef,
    (arguments, widths): (&[Argument], Option<&[usize]>),
    key_default: bool,
    diagnostics: &mut Diagnostics,
    use_typer: impl FnOnce(&mut Typer<'_>, &FieldScope<'_>) -> R,
) -> Option<R> {
    let owner = program.modules.get(field.module)?;
    let declared = owner.declarations.get(field.declaration)?;
    let Detail::Struct(read) = owner.details.get(field.declaration)? else {
        return None;
    };
    let member = read.fields.get(field.field)?;
    let initialized = field_initializer(program, declared, member)?;
    let map = read.single_arguments_in(arguments, widths);
    let type_packs = crate::key_types::applied_packs(read, arguments, widths);
    let packs = PackTypes::new(&read.generics, &type_packs);
    // GEN-13: the type of a generic value parameter can name another.
    let mut signature = Signature::of_struct(read);
    for generic in &mut signature.generics {
        if let GenericKind::Value(ty) = &mut generic.kind {
            *ty = substitute_within(ty, &map);
        }
    }
    let active = !map.is_empty() || !type_packs.is_empty();
    let project = |ty: &Type| {
        program.resolve_instance_type(
            packs
                .project(ty, &map)
                .unwrap_or_else(|_| substitute_within(ty, &map)),
        )
    };
    super::tables::field_default(owner, initialized, active, &map, project, |defaults| {
        let env = Env {
            inputs: InstanceInputs {
                arguments: Some(map.iter().map(|(at, arg)| (*at, (*arg).clone())).collect()),
                pack_inputs: (!type_packs.is_empty()).then_some(PackInputs {
                    values: &[],
                    types: &packs,
                }),
                key_default,
                ..Default::default()
            },
            ..Env::new(program, owner, declared, &signature, defaults)
        };
        let mut typer = Typer::from_env(env, defaults.selecting, diagnostics);
        let scope = FieldScope {
            initialized,
            member,
            generics: &signature.generics,
            map: &map,
        };
        Some(use_typer(&mut typer, &scope))
    })
}

/// The defaults of a struct's fields.
#[ext(FieldDefaults)]
impl Program {
    /// TYPE-5: true where the arguments a struct is applied to can decide
    /// something of the default of `field`: its type, or its value.
    pub(crate) fn field_default_depends(&self, field: FieldRef) -> bool {
        let Some(Detail::Struct(read)) = self
            .modules
            .get(field.module)
            .and_then(|owner| owner.details.get(field.declaration))
        else {
            return false;
        };
        let own: Vec<Location> = read.generics.iter().map(|generic| generic.at).collect();
        let Some(member) = read.fields.get(field.field).filter(|_| !own.is_empty()) else {
            return false;
        };
        // Only a field whose type takes `null` may write it (TYPE-4), and
        // a field that overrides a parent's default writes no type.
        self.declared_field_default(field).is_some_and(|default| {
            !matches!(default.value.kind, ExprKind::Literal(Value::Null))
                && member
                    .ty
                    .as_ref()
                    .is_none_or(|ty| default.depends_on_generics(ty, &own))
        })
    }

    /// TYPE-5: true where the default of `field` is written out again for
    /// each application of the struct that writes it. One of a struct with
    /// no generic parameter, a `null` and an empty collection are taken as
    /// the declaration read them.
    pub(crate) fn reads_field_default_per_application(&self, field: FieldRef) -> bool {
        let generic = self.modules.get(field.module).is_some_and(|owner| {
            matches!(
                owner.details.get(field.declaration),
                Some(Detail::Struct(read)) if !read.generics.is_empty()
            )
        });
        generic
            && self
                .declared_field_default(field)
                .is_some_and(|default| match &default.value.kind {
                    ExprKind::Literal(Value::Null) => false,
                    ExprKind::Sequence(entries) => !entries.is_empty(),
                    ExprKind::Pairs(entries) => !entries.is_empty(),
                    _ => true,
                })
    }

    /// The default of `field` as its declaration reads it.
    pub(crate) fn declared_field_default(&self, field: FieldRef) -> Option<&DefaultExpr> {
        self.modules
            .get(field.module)?
            .defaults
            .get(field.declaration)?
            .get(field.field)?
            .as_ref()
    }

    /// TYPE-5 and UNIT-7: the default of `field` read in its struct's lexical
    /// scope with `arguments` in place, as a value of `expected`. Where it is
    /// read for a constant key (`key_default`), the keys in it read no further
    /// default so.
    pub(crate) fn applied_field_default(
        &self,
        field: FieldRef,
        (arguments, widths): (&[Argument], Option<&[usize]>),
        expected: &Type,
        key_default: bool,
        diagnostics: &mut Diagnostics,
    ) -> Option<DefaultExpr> {
        let applied = (arguments, widths);
        with_field_default(
            self,
            field,
            applied,
            key_default,
            diagnostics,
            |typer, scope| {
                let (initialized, member) = (scope.initialized, scope.member);
                // UNIT-8: read as the declaration reads it, as a value of
                // what the field's type publishes (TYPE-9, TYPE-11).
                let published = parameter_default_type(expected, member.null_default);
                let value = typer.expression_use(initialized, Some(published));
                let place = format!("the field `{}`", member.name);
                let value = typer.fit_default(value, expected, published, &place);
                // UNIT-8 and ERR-9: an argument can make evaluation of the cold
                // default fail when the generic declaration alone could not tell.
                if !typer.results.diagnostics.has_errors()
                    && typer
                        .typed_field_initializer(initialized, published, scope.generics, scope.map)
                        .is_ok_and(|constant| constant.evaluation_failed())
                {
                    typer.report_failed_default(value.at, &member.name);
                }
                typer.take_default(value)
            },
        )
    }

    /// The arguments of the struct that writes this default, following only
    /// parents that supply it. UNIT-9: the last parent read gives the
    /// default, so they are the arguments on that parent's path.
    pub(crate) fn field_arguments(
        &self,
        field: FieldRef,
        structure: &Type,
    ) -> Option<(Vec<Argument>, Option<crate::types::StructWidths>)> {
        let mut current = structure.clone();
        let mut budget = crate::INSTANCES;
        // A cycle of inheritance, which has been reported, ends here.
        let mut seen = std::collections::HashSet::new();
        loop {
            let Type::Named {
                module,
                declaration,
                arguments,
                widths,
                ..
            } = current
            else {
                return None;
            };
            if (module, declaration) == (field.module, field.declaration) {
                return Some((arguments, widths));
            }
            if !seen.insert((module, declaration)) {
                return None;
            }
            let Some(Detail::Struct(read)) = self.modules[module].details.get(declaration) else {
                return None;
            };
            budget = budget.checked_sub(1)?;

            // The last parent whose members take this default gives it. A
            // parent that gives another default, or none, does not.
            let mut parents = read.parents.iter().rev().filter_map(|parent| {
                self.checked_struct_type_in(read, &arguments, widths.as_deref(), parent)
            });
            let supplier = parents.find(|parent| {
                let Type::Named {
                    module, declaration, ..
                } = *parent
                else {
                    return false;
                };
                self.modules[module]
                    .details
                    .get(declaration)
                    .is_some_and(|detail| {
                        matches!(detail, Detail::Struct(read) if read.members.iter().any(|member| member.default == Some(field)))
                    })
            })?;
            current = supplier;
        }
    }
}

/// TYPE-5: a field's initializer belongs to its defining struct.
pub(super) fn field_initializer<'p>(
    program: &'p Program,
    declaration: &Declaration,
    field: &crate::types::Field,
) -> Option<Written<'p>> {
    let owner = declaration.typing_owner();
    let body = program.body_tree.owner(owner);
    let member = body.declaration.members.iter().find(|member| {
        member
            .name
            .as_ref()
            .is_some_and(|name| name.span == field.at.span)
    })?;
    let default = program.operand_use(owner, member.default?);
    default.child_use(default.used)
}

/// UNIT-8: a temporal input's default is the ordinary value its
/// constant can publish. A window takes one arrival (TYPE-11); an
/// atomic takes its whole payload (TYPE-9). Written null marks omission.
pub(super) fn parameter_default_type(ty: &Type, null: bool) -> &Type {
    match ty.omission_removed() {
        Type::RollingWindow { value, .. } | Type::Atomic(value) if !null => value,
        Type::RollingWindow { .. } | Type::Atomic(_) | Type::Signal | Type::Endpoint(_) => {
            &Type::Unknown
        }
        _ => ty,
    }
}

/// True for a type that is a temporal shape and no ordinary value
/// type, under a `?` or not: a window, an atomic, a signal, an
/// endpoint. What a default of one is held to is not settled.
pub(super) fn shaped(ty: &Type) -> bool {
    matches!(
        not_null(Some(ty)),
        Some(Type::RollingWindow { .. } | Type::Atomic(_) | Type::Signal | Type::Endpoint(_))
    )
}

impl<'a> Typer<'a> {
    /// EXPR-7: a tuple index is a constant within its length. Read it
    /// as UNIT-13 reads other constants and retain the folded position.
    /// Type settlement can recover the type without reporting until
    /// the instance checks its destinations.
    pub(super) fn tuple_index(
        &mut self,
        base: &Type,
        index: &mut Expr,
        written: Option<Written<'_>>,
        report: bool,
    ) -> Type {
        let Type::Tuple(elements) = atomic_payload(base) else {
            return Type::Unknown;
        };
        // GEN-7b, GEN-17: a suffix does not shift the positional keys of
        // a leading spread. A prefix would shift them.
        if self.modes.admitting_branch()
            && let [element, ..] = elements.as_slice()
            && let ExprKind::Local(local) = index.kind
            && let Some(binding) = self.flow.locals().get(local)
            && let Some(pack) = self.flow.symbolic_pack(binding.at)
        {
            let pattern = match element {
                Type::Expansion { pack: at, pattern } if *at == pack => Some(pattern.as_ref()),
                Type::Parameter { at, .. } if *at == pack => Some(element),
                _ => None,
            };
            if let Some(pattern) = pattern
                && let Some(name) = crate::pack_types::pack_name(pattern, pack)
            {
                let member = Type::PackMember {
                    pack,
                    name,
                    key: Constant {
                        text: binding.name.clone(),
                        value: ConstantValue::Parameter {
                            name: binding.name.clone(),
                            at: binding.at,
                        },
                    },
                    by_position: false,
                    sequence: None,
                };
                return crate::declared::expand_pattern(pattern, pack, &member);
            }
        }
        match self.constant_index(index, written) {
            Ok(ConstantValue::Int(position)) => {
                if let Some(ty) = tuple_element(self.env.program, elements, position) {
                    // EXPR-7: normalize negative indices to their non-negative
                    // position when the tuple's length is fixed so downstream
                    // stages see only `0..len`.
                    let resolved = resolved_tuple_position(self.env.program, elements, position)
                        .unwrap_or(position);
                    index.kind = ExprKind::Literal(Value::Int(resolved));
                    index.ty = INTEGER.clone();
                    return ty;
                }
            }
            Err(Fault::NotConstant) => {}
            // LEX-12: a constant computed from a zoned datetime with no
            // offset is worked out as the program runs, so it selects no
            // element's type.
            Ok(value)
                if !crate::constant::worked_out(&value)
                    && let Some(node) = self.index_source(index, written)
                    && (self.constants_at(node))
                        .reads_left_out(self.env.program, (node.owner, node.used)) =>
            {
                if report {
                    self.results.diagnostics.emit(error(
                        Category::Type,
                        codes::TUPLE_INDEX,
                        index.at,
                        format!(
                            "a tuple's index is a compile-time constant that selects the \
                             element's type, and this is none: {}",
                            crate::constant::LEFT_OUT
                        ),
                        "EXPR-7",
                    ));
                }
                return Type::Unknown;
            }
            // GEN-7l: an index a generic argument decides selects its
            // element in the instance, where the place that takes it is
            // checked. ERR-9: one whose evaluation fails, `t[XS[9]]`, has
            // no value to be within the length or not.
            Ok(value) => {
                if let Some(node) = self.index_source(index, written)
                    && !self.defer_value_check(&value, node)
                    && report
                {
                    self.report_failed_computation(node, INTEGER, index.at, "the index of a tuple");
                }
                return Type::Unknown;
            }
            // A module's failed constant is reported where it is
            // declared, and like any reported fault does not establish
            // the type of the element.
            Err(_) => return Type::Unknown,
        }
        // FN-3: a connection where a constant is required rejects as
        // `connection.as_constant`; the `tuple.index` row (EXPR-7)
        // leaves that case to it. An index whose category awaits the
        // instance's selection is checked there (GEN-7).
        let category = if self.modes.graph() {
            self.category(index)
        } else {
            ValueCategory::Value
        };
        if category == ValueCategory::Unsettled {
            return Type::Unknown;
        }
        if report && category == ValueCategory::Connection {
            self.results.diagnostics.emit(error(
                Category::Phase,
                codes::CONNECTION_AS_CONSTANT,
                index.at,
                "a tuple's index is a constant that selects the element's type, and this is a \
                 connection"
                    .to_string(),
                "FN-3",
            ));
        } else if report {
            let length = exact_tuple_length(self.env.program, elements);
            self.results
                .diagnostics
                .emit(outside_tuple(index.at, length));
        }
        Type::Unknown
    }

    /// Whether the operators of `value`, as it was read, are those that the
    /// constant reader works out. One that a program adds is the program's own
    /// code (GEN-4a), and what it gives is not known here.
    pub(super) fn answered_by_core(&self, value: &Expr) -> bool {
        let program = self.env.program;
        let mut core = true;
        value.walk(&mut |part| {
            if matches!(
                part.kind,
                ExprKind::Call {
                    form: Form::Binary(_) | Form::Unary(_),
                    ..
                }
            ) {
                core &= crate::known_constants::builtin_operation(program, part);
            }
        });
        core
    }

    /// Whether the constant reader works out the bounds of the range
    /// `sequence`: an operator of the program's own in one gives a count that
    /// is not known here, and the range stays as it is written.
    pub(super) fn bounds_answered_by_core(&self, sequence: &Expr) -> bool {
        match &sequence.kind {
            ExprKind::Range { lower, upper } => {
                self.answered_by_core(lower) && self.answered_by_core(upper)
            }
            _ => false,
        }
    }

    /// EXPR-7, UNIT-13: use the same integer constants for lists and tuples.
    pub(super) fn constant_index(
        &self,
        index: &Expr,
        written: Option<Written<'_>>,
    ) -> Result<ConstantValue, Fault> {
        // A wrong index type is reported by the normal fit.
        if !self.admits(INTEGER, &index.ty) {
            return Err(Fault::Reported);
        }
        match index.kind {
            ExprKind::Literal(Value::Int(position)) => Ok(ConstantValue::Int(position)),
            // CTRL-16: in a range's pass the name is a constant, and an operator
            // of the program's own over it still is not worked out here.
            _ if !self.flow.range_counts().is_empty() && !self.answered_by_core(index) => {
                Err(Fault::NotConstant)
            }
            _ => self
                .index_source(index, written)
                .map_or(Err(Fault::Reported), |node| {
                    self.checked_value(node, Some(INTEGER))
                }),
        }
    }

    /// The written index: given with a lexical read, kept for a later one.
    pub(super) fn index_source<'w>(
        &self,
        index: &Expr,
        written: Option<Written<'w>>,
    ) -> Option<Written<'w>>
    where
        'a: 'w,
    {
        written.or_else(|| self.retained_operand(Read::Key, index.at))
    }

    /// TYPE-7: a deferred constructor already names its enum. Complete
    /// the ordinary constructor check once its operand has a type.
    pub(super) fn settle_enum_from(&mut self, ty: &Type, value: &Expr) -> Option<ExprKind> {
        if !whole(&value.ty) {
            return None;
        }
        let argument = self
            .retained_operand(Read::EnumInput, value.at)
            .map(Written::retain);
        Some(self.enum_from_value(ty, value.clone(), argument.as_ref()))
    }

    /// TYPE-7: the enum `ty` constructed from `value`, written as
    /// `argument`: the member a constant names, or a construction the
    /// program makes when it runs.
    pub(super) fn enum_from_value(
        &mut self,
        ty: &Type,
        value: Expr,
        argument: Option<&SourceUse>,
    ) -> ExprKind {
        let Type::Named {
            name,
            module,
            declaration,
            kind: NamedKind::Enum,
            ..
        } = ty
        else {
            return ExprKind::Unread;
        };
        let (module, declaration) = (*module, *declaration);
        let value = self.ordinary_payload(value, |_, ty| {
            matches!(ty, Type::Scalar(Scalar::I64 | Scalar::Str))
        });
        if !matches!(value.ty, Type::Scalar(Scalar::I64 | Scalar::Str)) {
            // What is not known has been reported (ERR-9).
            if !open(&value.ty) {
                self.results
                    .diagnostics
                    .emit(enum_argument_error(name, &value.ty, value.at));
            }
            return ExprKind::Unread;
        }
        match argument.and_then(|argument| self.member_constructed(module, declaration, argument)) {
            // A constant that names a member is that member: `Side(0)`
            // is `Side.buy`, wherever a member is looked for, a `switch`
            // label and a `const` argument among them.
            Some(Ok(member)) => ExprKind::EnumMember {
                module,
                declaration,
                member,
            },
            Some(Err(missing)) => {
                let (given, missing) = match missing {
                    Missing::Number(given) => (None, format!("no member numbered {given}")),
                    Missing::Name(given) => {
                        let missing = format!("no member named `{given}`");
                        (Some(given), missing)
                    }
                };
                let members = Among::Members(module, declaration);
                self.results.diagnostics.emit(
                    error(
                        Category::Name,
                        codes::MEMBER_UNKNOWN,
                        value.at,
                        format!("`{name}` has {missing}"),
                        "TYPE-7",
                    )
                    .with_note("a member's name is matched exactly")
                    .seeking(
                        given.as_deref().unwrap_or_default(),
                        given.is_some().then_some(members),
                    ),
                );
                ExprKind::Unread
            }
            None => ExprKind::EnumFrom {
                module,
                declaration,
                value: Box::new(value),
            },
        }
    }

    /// The member an enum's construction from `argument` names, where
    /// that is a constant: its place among the members, `Ok`, or what
    /// the enum has none of, `Err`. `None` for a value that is no
    /// constant read here. TYPE-7: "`Side(1)` is the member whose
    /// number is 1, and `Side("buy")` the member of that exact name."
    ///
    /// A member whose number is not known says nothing sure of which
    /// numbers the enum has, and a number is then not looked for.
    fn member_constructed(
        &self,
        module: usize,
        declaration: usize,
        argument: &SourceUse,
    ) -> Option<Result<usize, Missing>> {
        let Some(Detail::Enum(read)) = self.env.program.modules[module].details.get(declaration)
        else {
            return None;
        };
        let members = &read.members;
        match self.source_constant(argument, None).ok()? {
            ConstantValue::Int(given) if members.iter().all(|member| member.value.is_some()) => {
                Some(
                    members
                        .iter()
                        .position(|member| member.value == Some(given))
                        .ok_or(Missing::Number(given)),
                )
            }
            ConstantValue::Str(given) => Some(
                members
                    .iter()
                    .position(|member| member.name == given)
                    .ok_or(Missing::Name(given)),
            ),
            // GEN-7l: the instance knows which member it is, or that it
            // is none.
            value => {
                self.defer_value_check(&value, argument.view());
                None
            }
        }
    }
}

impl<'a> Typer<'a> {
    /// GEN-3 and GEN-7: the one concrete type a positive requirement allows
    /// for a generic parameter of this declaration.
    pub(super) fn singleton_type_bound(&self, ty: &Type) -> Option<Type> {
        let bound = self.declared_type_bound(ty)?;
        let [only] = bound.as_slice() else {
            return None;
        };
        Some(only.clone())
    }

    /// GEN-7 D1: the finite set of types a positive requirement allows
    /// for a generic parameter of this declaration.
    pub(super) fn declared_type_bound(&self, ty: &Type) -> Option<Vec<Type>> {
        let Type::Parameter { at, .. } = ty else {
            return None;
        };
        if let Some(field) = self.flow.fields().iter().find(|field| field.at == *at) {
            return field.choices.clone();
        }
        let own = self.env.generic_locations();
        if !own.contains(at) {
            return None;
        }
        let condition = self.env.declaration.stated_condition(self.env.program)?;
        self.type_bound(&condition, *at, &own)
    }

    /// A positive bound on `parameter` in `condition`. A conjunction
    /// holds only within each known bound. A disjunction has a bound
    /// only if each alternative has one. Unknown comparisons keep a
    /// member in the bound.
    pub(super) fn type_bound(
        &self,
        condition: &SourceUse,
        parameter: Location,
        own: &[Location],
    ) -> Option<Vec<Type>> {
        // GEN-3c, GEN-7: only positive conjuncts link parameters throughout
        // the declaration. Join them before reading bounds so order is immaterial.
        if own.len() < 2 {
            return self.linked_type_bound(condition, own, &|at| at == parameter);
        }
        let index = own.iter().position(|at| *at == parameter)?;
        let mut links = petgraph::unionfind::UnionFind::<usize>::new(own.len());
        let mut equalities = Vec::new();
        super::operands::conjoined_terms(
            condition,
            &|term| term.predicate() == Some(Predicate::Equal),
            &mut equalities,
        );
        let slot = |node: SourceUse| {
            let at = self.bound_type_name(&node)?;
            own.iter().position(|other| *other == at)
        };
        for equality in equalities {
            if let Some((left, right)) = equality.predicate_pair()
                && let (Some(a), Some(b)) = (slot(left), slot(right))
            {
                links.union(a, b);
            }
        }
        self.linked_type_bound(condition, own, &|at| {
            own.iter()
                .position(|other| *other == at)
                .is_some_and(|other| links.find(index) == links.find(other))
        })
    }

    /// GEN-3c: only a bare type parameter can stand for another parameter.
    fn bound_type_name(&self, node: &SourceUse) -> Option<Location> {
        let at = self.named_parameter(node)?;
        self.env.signature.generics.iter().find_map(|generic| {
            (generic.at == at && matches!(generic.kind, GenericKind::Type | GenericKind::Plain))
                .then_some(at)
        })
    }

    /// GEN-7: intersect the bounds on every spelling of the same parameter.
    fn linked_type_bound(
        &self,
        condition: &SourceUse,
        own: &[Location],
        linked: &dyn Fn(Location) -> bool,
    ) -> Option<Vec<Type>> {
        let condition = &condition.condition_term();
        match condition.predicate() {
            Some(Predicate::Equal) => {
                let (left, right) = condition.predicate_pair()?;
                let (left, right) = (left.ungrouped(), right.ungrouped());
                // GEN-3c: either side can name the parameter.
                let other = if self.bound_type_name(&left).is_some_and(linked) {
                    right
                } else if self.bound_type_name(&right).is_some_and(linked) {
                    left
                } else {
                    return None;
                };
                let ty = self.env.written_of(other.owner, other.used)?;
                (whole(ty) && !mentions(ty, own)).then(|| vec![ty.clone()])
            }
            Some(Predicate::Membership) => {
                let (at, members) = self.stated_membership(condition, own, false, None)?;
                if !linked(at) {
                    return None;
                }
                members
                    .into_iter()
                    .map(|member| match member {
                        Argument::Type(ty) => Some(ty),
                        Argument::Constant(_) | Argument::NoResult => None,
                    })
                    .collect()
            }
            Some(Predicate::And | Predicate::Or) => {
                let (left, right) = condition.predicate_pair()?;
                let left = self.linked_type_bound(&left, own, linked);
                let right = self.linked_type_bound(&right, own, linked);
                if condition.predicate() == Some(Predicate::And) {
                    match (left, right) {
                        (Some(mut left), Some(right)) => {
                            left.retain(|ty| {
                                right
                                    .iter()
                                    .any(|other| same_type(ty, other) != Some(false))
                            });
                            Some(left)
                        }
                        (left, right) => left.or(right),
                    }
                } else if condition.predicate() == Some(Predicate::Or) {
                    let mut left = left?;
                    left.extend(right?);
                    Some(left)
                } else {
                    None
                }
            }
            _ => None,
        }
    }

    /// Whether a part of `ty` is of a pack, whose types no finite domain of
    /// an ordinary parameter supplies (GEN-10, GEN-17).
    pub(super) fn names_a_pack(&self, ty: &Type) -> bool {
        let packs: Vec<_> = (self.env.signature.generics.iter())
            .filter(|parameter| matches!(parameter.kind, GenericKind::Pack { .. }))
            .map(|parameter| parameter.at)
            .collect();
        mentions(ty, &packs)
            || ty.any_part(
                &|part| match part {
                    Type::PackMember { .. } | Type::Expansion { .. } => true,
                    // GEN-17: no part of `const fn(...{Ps})` is Ps.
                    Type::Function(function) => function.named_pack.is_some(),
                    _ => false,
                },
                &|_| false,
            )
    }

    /// A relation that names the known members of one generic parameter.
    pub(super) fn stated_membership(
        &self,
        relation: &SourceUse,
        own: &[Location],
        dependent_types: bool,
        quantified: Option<Location>,
    ) -> Option<(Location, Vec<Argument>)> {
        let (left, right) = relation.predicate_pair()?;
        let predicate = relation.predicate();
        // GEN-3b.5: either side of equality can name the parameter.
        let (at, written) = self
            .relation_members(predicate, &left, &right)
            .or_else(|| {
                if predicate == Some(Predicate::Equal) {
                    self.relation_members(predicate, &right, &left)
                } else {
                    None
                }
            })?;
        let kind = if quantified == Some(at) {
            &GenericKind::Type
        } else {
            let generics = &self.env.signature.generics;
            &generics.iter().find(|generic| generic.at == at)?.kind
        };
        let within = predicate == Some(Predicate::Membership);
        // A set can name other ordinary parameters, alone or in a type
        // written with them, `list<U>`. Its alternatives are supplied by
        // those parameters' own finite domains (GEN-3, GEN-7).
        // GEN-3e.3: `T is S` names S as its one member. The caller tells
        // whether a struct that inherits from it is another.
        let is = predicate == Some(Predicate::Is);
        let type_at = |node: &SourceUse| -> Option<Type> {
            let ty = self.env.written_of(node.owner, node.used)?;
            // GEN-3e: only a concrete right operand closes the domain.
            if is
                && !dependent_types
                && super::fit::abstract_struct(self.env.program, ty) != Some(false)
            {
                return None;
            }
            let ordinary = dependent_types && (within || is) && !self.names_a_pack(ty);
            (whole(ty) && (ordinary || !mentions(ty, own))).then(|| (*ty).clone())
        };
        let members: Vec<Argument> = match kind {
            GenericKind::Type | GenericKind::Plain => written
                .iter()
                .map(|member| type_at(member).map(Argument::Type))
                .collect::<Option<Vec<_>>>()?,
            GenericKind::Value(ty) if within => written
                .iter()
                .map(|member| {
                    let value = self.source_constant(member, Some(ty)).ok()?;
                    (crate::constant::worked_out(&value) && !value.names_one_of(own)).then(|| {
                        Argument::Constant(Constant {
                            text: member.text().trim().to_string(),
                            value,
                        })
                    })
                })
                .collect::<Option<Vec<_>>>()?,
            _ => return None,
        };
        (!members.is_empty()).then_some((at, members))
    }

    /// GEN-3: the parameter that `left` names in a relation, and what
    /// `right` says it is: each member of a written set, or the one operand
    /// of `==` and `is`.
    pub(super) fn relation_members(
        &self,
        predicate: Option<Predicate>,
        left: &SourceUse,
        right: &SourceUse,
    ) -> Option<(Location, Vec<SourceUse>)> {
        let at = self.named_parameter(left)?;
        let right = right.ungrouped();
        let members = match predicate? {
            Predicate::Membership if right.constraint_set() => right.parts().collect(),
            Predicate::Equal | Predicate::Is => vec![right],
            _ => return None,
        };
        Some((at, members))
    }

    /// The parameter that an operand of a relation names alone.
    pub(super) fn named_parameter(&self, operand: &SourceUse) -> Option<Location> {
        // EXPR-1, GEN-3: grouping a parameter preserves its binding.
        let operand = operand.ungrouped();
        if !operand.named_type() && operand.bare_name().is_none() {
            return None;
        }
        match self.binding(&operand)? {
            Binding::Local { at, .. } => Some(*at),
            _ => None,
        }
    }
}

/// TYPE-7: the enum constructor cannot take an argument of this type.
pub(super) fn enum_argument_error(name: &str, ty: &Type, at: Location) -> Diagnostic {
    error(
        Category::Type,
        codes::TYPE_MISMATCH,
        at,
        format!(
            "`{name}` is constructed from a member's number, an `i64`, or its name, \
             a `str`, and this is `{ty}`"
        ),
        "TYPE-7",
    )
}

/// The expression that reads a constant supplied to a generic value parameter.
#[ext(ConstantExpressions)]
impl Program {
    /// OPS-2, ERR-12: reconstruct a box read at its own type before
    /// comparison or conversion to a forwarded parameter's type.
    pub(crate) fn box_operand(&self, value: &ConstantValue, at: Location) -> Option<Expr> {
        let (required, source) = match value {
            ConstantValue::BoxRead(required, source) => (*required, source.as_ref()),
            _ => (false, value),
        };
        let mut ty = Type::Scalar(Scalar::Any);
        if !required {
            ty = Type::Nullable(Box::new(ty));
        }
        Some(Expr {
            kind: self.constant(source, &ty, at)?,
            ty,
            at,
            category: ValueCategory::Unsettled,
            widened: false,
        })
    }

    /// TYPE-14: lift a named nullable before deciding whether the
    /// destination also requires a null read (ERR-12).
    pub(crate) fn lifted_box(
        &self,
        payload: &Type,
        value: &ConstantValue,
        at: Location,
    ) -> Option<Expr> {
        let source = self.declared_constant(value, at)?;
        if !matches!(&source.ty, Type::Nullable(inner) if **inner == *payload) {
            return None;
        }
        Some(Expr {
            kind: ExprKind::NullableValue(Box::new(source)),
            ty: Type::Nullable(Box::new(Type::Scalar(Scalar::Any))),
            at,
            category: ValueCategory::Unsettled,
            widened: false,
        })
    }

    /// EXPR-6, GEN-8: the negation, the connective or the comparison of two
    /// boxes that `value` leaves to the run, as [`Self::constant`] gives it.
    pub(crate) fn boolean_constant(&self, value: &ConstantValue, at: Location) -> Option<ExprKind> {
        use crate::hir::UnaryOperator;
        let written = |kind: ExprKind, ty: Type| Expr {
            kind,
            ty,
            at,
            category: ValueCategory::Unsettled,
            widened: false,
        };
        let part = |value: &ConstantValue| {
            let ty = Type::Scalar(Scalar::Bool);
            Some(Box::new(written(self.constant(value, &ty, at)?, ty)))
        };
        match value {
            // Read the Boolean operand before negating it. TYPE-14: the
            // comparison may depend on both boxes being absent.
            ConstantValue::Unary(operator @ UnaryOperator::Not, operand) => Some(ExprKind::Unary {
                operator: *operator,
                operand: part(operand)?,
            }),
            // A connective keeps the order of its operands, and evaluates the
            // right one only where the left does not settle it.
            ConstantValue::Binary(
                operator @ (BinaryOperator::And | BinaryOperator::Or),
                left,
                right,
            ) => Some(ExprKind::Binary {
                operator: *operator,
                left: part(left)?,
                right: part(right)?,
                test_candidates: None,
            }),
            _ => {
                let (operator, left, right) = value.boxed_comparison(self)?;
                let mut left = self.box_operand(left, at)?;
                let right = self.box_operand(right, at)?;
                // TYPE-8, OPS-2: a comparison of two `any?` stays one where
                // each operand is a required read forwarded to it.
                let any = Type::Scalar(Scalar::Any);
                if value.required_boxes().is_none() && left.ty == any && right.ty == any {
                    left = written(
                        ExprKind::NullableValue(Box::new(left)),
                        Type::Nullable(Box::new(any)),
                    );
                }
                Some(ExprKind::Binary {
                    operator,
                    left: Box::new(left),
                    right: Box::new(right),
                    test_candidates: None,
                })
            }
        }
    }

    /// A constant a generic value parameter is given, `value` of type
    /// `ty`, as the expression that reads it, written at `at`: `None`
    /// for one whose value is not held. A list, string set and tuple
    /// have each element as its own expression.
    pub(crate) fn constant(
        &self,
        value: &ConstantValue,
        ty: &Type,
        at: Location,
    ) -> Option<ExprKind> {
        // UNIT-13: retain the declaration's type when reading a name,
        // field or entry. TYPE-14, GEN-8: a payload becomes a nullable
        // value at the generic parameter's type.
        let read = match value {
            ConstantValue::Named { .. }
            | ConstantValue::Field(..)
            | ConstantValue::Entry(..)
            | ConstantValue::Octets { .. } => Some(self.declared_constant(value, at)?),
            ConstantValue::BoxRead(..) => Some(self.box_operand(value, at)?),
            ConstantValue::Boxed(payload, value, true) => self.lifted_box(payload, value, at),
            _ => None,
        };
        // GEN-13: retain the reference to the original initializer at the
        // proven list size, including a payload about to be lifted.
        let read = read.map(|mut read| {
            let target = match ty {
                Type::Nullable(payload) if !matches!(read.ty, Type::Nullable(_)) => {
                    payload.as_ref()
                }
                _ => ty,
            };
            if read.ty != *target && crate::constant::sized_name(self, value, &read.ty, target) {
                read.ty = target.clone();
            }
            // TYPE-3: a child that is held by its name.
            if crate::constant::inherits(&read.ty, target, self) {
                let at = read.at;
                read = Expr::unsettled(ExprKind::Widen(Box::new(read)), target.clone(), at);
            }
            read
        });
        if let Type::Nullable(payload) = ty {
            let inner = match read {
                Some(read) if read.ty == *ty => return Some(read.kind),
                Some(read) if read.ty == **payload => read,
                Some(_) => return None,
                None if matches!(value, ConstantValue::Null) => Expr {
                    kind: ExprKind::Literal(Value::Null),
                    ty: ty.clone(),
                    at,
                    category: ValueCategory::Unsettled,
                    widened: false,
                },
                None => Expr {
                    kind: self.constant(value, payload, at)?,
                    ty: (**payload).clone(),
                    at,
                    category: ValueCategory::Unsettled,
                    widened: false,
                },
            };
            return Some(ExprKind::NullableValue(Box::new(inner)));
        }
        if let Some(read) = read {
            // ERR-12: a call can supply a present or absent optional box.
            if *ty == Type::Scalar(Scalar::Any)
                && matches!(&read.ty, Type::Nullable(inner) if **inner == *ty)
            {
                return Some(ExprKind::NullRead {
                    value: Box::new(read),
                    raise: crate::hir::Raise::Execution,
                    code: crate::hir::NULL_READ_CODE,
                });
            }
            return (read.ty == *ty).then_some(read.kind);
        }
        let element = |value: &ConstantValue, ty: &Type| -> Option<Expr> {
            // TYPE-3: a struct in the place of its parent keeps its own type.
            let ty = match (value, ty) {
                (
                    ConstantValue::Struct(actual, _),
                    Type::Named {
                        kind: NamedKind::Struct,
                        ..
                    },
                ) => &**actual,
                _ => ty,
            };
            Some(Expr {
                kind: self.constant(value, ty, at)?,
                ty: ty.clone(),
                at,
                category: ValueCategory::Unsettled,
                widened: false,
            })
        };
        match value {
            ConstantValue::Unary(crate::hir::UnaryOperator::Not, _) | ConstantValue::Binary(..)
                if *ty == Type::Scalar(Scalar::Bool) =>
            {
                self.boolean_constant(value, at)
            }
            // TYPE-8, GEN-5k: reconstruct the typed payload before boxing
            // it. In particular a nullable needs its own NullableValue.
            ConstantValue::Boxed(payload, value, _) if *ty == Type::Scalar(Scalar::Any) => {
                Some(ExprKind::Widen(Box::new(element(value, payload)?)))
            }
            // TYPE-7: a member is known by its name, and the enum is
            // the parameter's type.
            ConstantValue::Member(named) => {
                let Type::Named {
                    module,
                    declaration,
                    ..
                } = ty
                else {
                    return None;
                };
                let Some(Detail::Enum(read)) = self.modules.get(*module)?.details.get(*declaration)
                else {
                    return None;
                };
                let member = read
                    .members
                    .iter()
                    .position(|member| member.name == named.name)?;
                Some(ExprKind::EnumMember {
                    module: *module,
                    declaration: *declaration,
                    member,
                })
            }
            // TYPE-3, GEN-13: a child is a value of its parent's type, and
            // keeps its own fields.
            ConstantValue::Struct(actual, _) if crate::constant::inherits(actual, ty, self) => {
                Some(ExprKind::Widen(Box::new(element(value, ty)?)))
            }
            // GEN-13, TYPE-5: a concrete instance reads a construction
            // with each field at its applied type.
            ConstantValue::Struct(actual, fields) if **actual == *ty => {
                let Type::Named {
                    module,
                    declaration,
                    arguments,
                    ..
                } = ty
                else {
                    return None;
                };
                let Detail::Struct(read) = self.modules.get(*module)?.details.get(*declaration)?
                else {
                    return None;
                };
                let bindings: Vec<_> = read.generics.iter().map(|g| g.at).zip(arguments).collect();
                let mut given = Vec::with_capacity(fields.len());
                for (name, value) in fields {
                    let index = read
                        .members
                        .iter()
                        .position(|member| member.name == *name)?;
                    let field = substitute_within(&read.members[index].ty, &bindings);
                    given.push(crate::hir::Argument {
                        parameter: Some(index),
                        pack: None,
                        value: element(value, &field)?,
                    });
                }
                Some(ExprKind::Construct {
                    module: *module,
                    declaration: *declaration,
                    arguments: given,
                    infer_types: false,
                    defaulted: Vec::new(),
                    pending: Default::default(),
                })
            }
            ConstantValue::List(values) => {
                let Type::List { element: of, .. } = ty else {
                    return None;
                };
                values
                    .iter()
                    .map(|value| element(value, of))
                    .collect::<Option<Vec<Expr>>>()
                    .map(ExprKind::Sequence)
            }
            ConstantValue::StringSet(_) | ConstantValue::Set(_, _) | ConstantValue::Dict(_, _) => {
                self.keyed_constant(value, ty, at)
            }
            ConstantValue::Tuple(values) => match ty {
                Type::Tuple(elements) if elements.len() == values.len() => values
                    .iter()
                    .zip(elements)
                    .map(|(value, of)| element(value, of))
                    .collect::<Option<Vec<Expr>>>()
                    .map(ExprKind::Tuple),
                // GEN-2d, TYPE-3: an evaluated struct default stores one
                // constant per field, including fields the constructor omitted.
                Type::Named {
                    module,
                    declaration,
                    ..
                } => {
                    let fields = self.field_types(ty)?;
                    if fields.len() != values.len() {
                        return None;
                    }
                    let arguments = values
                        .iter()
                        .zip(&fields)
                        .enumerate()
                        .map(|(index, (value, ty))| {
                            Some(crate::hir::Argument {
                                parameter: Some(index),
                                pack: None,
                                value: element(value, ty)?,
                            })
                        })
                        .collect::<Option<_>>()?;
                    Some(ExprKind::Construct {
                        module: *module,
                        declaration: *declaration,
                        arguments,
                        infer_types: false,
                        defaulted: Vec::new(),
                        pending: crate::hir::PendingFields::default(),
                    })
                }
                _ => None,
            },
            // A literal's value: an integer, a float, a string.
            value => value.literal().map(ExprKind::Literal),
        }
    }

    /// [`Self::constant`] of a set or a dictionary (EXPR-9): its members, or
    /// its entries, each as a value of what `of` says of it.
    pub(crate) fn keyed_constant(
        &self,
        value: &ConstantValue,
        of: &Type,
        at: Location,
    ) -> Option<ExprKind> {
        let part = |value: &ConstantValue, ty: &Type| -> Option<Expr> {
            Some(Expr {
                kind: self.constant(value, ty, at)?,
                ty: ty.clone(),
                at,
                category: ValueCategory::Unsettled,
                widened: false,
            })
        };
        // Under `any`, each part says its own type.
        let other = matches!(of, Type::Scalar(Scalar::Any)).then_some(of);
        value.collection(of, other, &part)
    }

    /// The expression, at `at`, that reads a constant held by its name
    /// (UNIT-13), or a field or an entry of one: `settings`, `outer.inner`,
    /// `DATA[0]`. `None` for any other, and for one that is no compile-time
    /// constant (LEX-12).
    pub(crate) fn declared_constant(&self, value: &ConstantValue, at: Location) -> Option<Expr> {
        let (kind, ty) = match value {
            ConstantValue::Octets { read, .. } => return self.declared_constant(read, at),
            ConstantValue::Named {
                module,
                declaration,
                offset_left_out: false,
                ..
            } => {
                let Detail::Constant(ty) = self.modules.get(*module)?.details.get(*declaration)?
                else {
                    return None;
                };
                let (module, declaration) = (*module, *declaration);
                (
                    ExprKind::Constant {
                        module,
                        declaration,
                    },
                    ty.clone(),
                )
            }
            ConstantValue::Field(of, name, _) => {
                let base = self.declared_constant(of, at)?;
                // TYPE-2: a property of a date that a call computes.
                if let Type::Scalar(scalar) = base.ty {
                    let (member, property) = scalar.property(name)?;
                    let base = Box::new(base);
                    return Some(Expr {
                        kind: ExprKind::Field { base, member },
                        ty: property.ty(),
                        at,
                        category: ValueCategory::Unsettled,
                        widened: false,
                    });
                }
                let Type::Named {
                    module,
                    declaration,
                    ..
                } = &base.ty
                else {
                    return None;
                };
                let Detail::Struct(read) = self.modules.get(*module)?.details.get(*declaration)?
                else {
                    return None;
                };
                let member = read.members.iter().position(|field| field.name == *name)?;
                let ty = self.field_types(&base.ty)?.get(member)?.clone();
                let base = Box::new(base);
                (ExprKind::Field { base, member }, ty)
            }
            // EXPR-7: the value it is read from is not worked out, so an
            // index outside it fails where the read is evaluated.
            ConstantValue::Entry(of, key, source) => {
                let base =
                    self.declared_constant(source.dictionary.as_deref().unwrap_or(of), at)?;
                let (index, ty) = self.declared_entry(&base.ty, key, at)?;
                let (base, index) = (Box::new(base), Box::new(index));
                (ExprKind::Index { base, index }, ty)
            }
            _ => return None,
        };
        Some(Expr {
            kind,
            ty,
            at,
            category: ValueCategory::Unsettled,
            widened: false,
        })
    }

    /// The index or key `key` of a constant of type `of`, written at `at`,
    /// and the type of the entry there (EXPR-7). A position of a tuple is
    /// given from its start.
    pub(crate) fn declared_entry(
        &self,
        of: &Type,
        key: &ConstantValue,
        at: Location,
    ) -> Option<(Expr, Type)> {
        let whole = Type::Scalar(Scalar::I64);
        let from_start;
        let mut key = key;
        let (key_type, entry) = match of {
            Type::List { element, .. } => (&whole, (**element).clone()),
            Type::Scalar(Scalar::Str) => (&whole, of.clone()),
            Type::Scalar(Scalar::Bytes) => (&whole, whole.clone()),
            Type::Dict { key, value } => (key.as_ref(), (**value).clone()),
            // The position selects the element's type.
            Type::Tuple(elements) => {
                let ConstantValue::Int(index) = *key else {
                    return None;
                };
                let position = crate::constant::position(index, elements.len())?;
                from_start = ConstantValue::Int(i64::try_from(position).ok()?);
                key = &from_start;
                (&whole, elements[position].clone())
            }
            _ => return None,
        };
        let key = Expr {
            kind: self.constant(key, key_type, at)?,
            ty: key_type.clone(),
            at,
            category: ValueCategory::Unsettled,
            widened: false,
        };
        Some((key, entry))
    }
}
