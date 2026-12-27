//! Fit and validate generic value defaults after inference (GEN-2d, GEN-13).

use hgl_diagnostics::{Category, Location};

use super::{default_fails, defaulted_argument, failing_default, generic_value_place};
use crate::constant::Fault;
use crate::declared::names_parameter;
use crate::program::Declaration;
use crate::types::{Argument, Constant, ConstantValue, GenericKind, GenericParameter, Type};
use crate::values::fit::whole;
use crate::values::operands::{SourceOperands, constant_text, generic_default};
use crate::values::{SourceUse, Typer};
use crate::{codes, error};

impl Typer<'_> {
    /// GEN-2d, GEN-13: apply the defaults left after inference. A graph
    /// can do this at the settled call without rereading written values.
    pub(in crate::values) fn generic_defaults(
        &mut self,
        at: Location,
        declaration: &Declaration,
        generics: &[GenericParameter],
        defaulted: &[usize],
        found: &mut [Option<Argument>],
    ) {
        let own: Vec<_> = generics.iter().map(|generic| generic.at).collect();
        let before_reports = self.results.diagnostics.len();
        // GEN-2d, GEN-13: a provisional value used to place arguments
        // may still need conversion (EXPR-5). Rebuild ordinary defaults
        // from their fitted dependencies, keeping callback laws (GEN-18).
        // A graph may not have a whole place yet. Preserve the provisional
        // arguments for instance replay and for recovery after a mismatch.
        let mut provisional = Vec::new();
        for &index in defaulted {
            if let Some(default) = generic_default(self.env.program, declaration, &generics[index])
                && crate::laws::predicate(default.body(), default.used).is_none()
                && let Some(argument) = found[index].take()
            {
                provisional.push((index, argument));
            }
        }
        'fit: loop {
            let mut changed = false;
            for &index in defaulted {
                if found[index].is_some() {
                    continue;
                }
                let generic = &generics[index];
                let GenericKind::Value(declared) = &generic.kind else {
                    continue;
                };
                let Some(default) = generic_default(self.env.program, declaration, generic) else {
                    continue;
                };
                // GEN-18 is evaluated against the static function argument
                // by the call reader, rather than by the cold constant reader.
                if crate::laws::predicate(default.body(), default.used).is_some() {
                    continue;
                }
                // A default that is not of the type as it is declared is
                // reported there (`signatures`). One whose type names a
                // type parameter is of it for one call and not another: the
                // `2` of `<T, const fallback: T = 2>` is no `str`.
                let expected = generic_value_place(declared, &own, found);
                match self.unfit_default(&default, &expected, declared) {
                    Some(Ok(value)) => {
                        // The default as a value of the type the call
                        // resolves (EXPR-5): the `f64` 2 where `T` is one.
                        let constant = Constant {
                            text: constant_text(&default),
                            value,
                        };
                        // UNIT-8: a default of a type the call decides was not
                        // judged where it is declared.
                        let dependent = names_parameter(declared)
                            && (self.typed_value(default.view(), Some(&expected)))
                                .is_ok_and(|read| read.evaluation_failed());
                        if dependent || default_fails(&constant, &own, found) {
                            self.results.diagnostics.emit(failing_default(
                                &generic.name,
                                &constant.text,
                                at,
                            ));
                            // What has been reported says nothing more (ERR-9).
                            found[index] = Some(Argument::Constant(Constant {
                                value: ConstantValue::Unknown,
                                ..constant
                            }));
                            changed = true;
                            continue;
                        }
                        if let Some(Argument::Constant(mut constant)) =
                            defaulted_argument(self.env.program, constant, index, &own, found)
                        {
                            // GEN-2d.7: a settled default must give a compile-time
                            // constant before the call's requirement is tested.
                            if !crate::constant::worked_out(&constant.value)
                                && !crate::constant::has_deferred_type_query(&constant.value)
                                && self.default_inputs_settled(&default, &own, found)
                            {
                                self.results.diagnostics.emit(error(
                                    Category::Type,
                                    codes::GENERIC_ARGUMENT_CONSTANT,
                                    at,
                                    format!(
                                        "this leaves `{}` to its default, `{}`, which gives no \
                                         compile-time constant for this call",
                                        generic.name, constant.text
                                    ),
                                    "GEN-8",
                                ));
                                constant.value = ConstantValue::Unknown;
                            }
                            found[index] = Some(Argument::Constant(constant));
                            changed = true;
                        }
                    }
                    Some(Err(described)) => {
                        self.results.diagnostics.emit(error(
                            Category::Type,
                            codes::TYPE_MISMATCH,
                            at,
                            format!(
                                "this leaves `{}` to its default, {described}, and `{}` is \
                                 `{expected}` here",
                                generic.name, generic.name
                            ),
                            "GEN-13",
                        ));
                        break 'fit;
                    }
                    None => {}
                }
            }
            if !changed || self.results.diagnostics.len() != before_reports {
                break;
            }
        }
        for (index, argument) in provisional {
            found[index].get_or_insert(argument);
        }
    }

    /// GEN-2d.7: check the written dependencies even if specialization
    /// lost a symbolic operand while folding the expression. A default
    /// with no generic reads is checked at its declaration (GEN-2d.8).
    fn default_inputs_settled(
        &self,
        default: &SourceUse,
        own: &[Location],
        found: &[Option<Argument>],
    ) -> bool {
        let mut reads = default.generic_reads(self.env.program).peekable();
        if reads.peek().is_none() {
            return false;
        }
        let mut symbolic = own.to_vec();
        symbolic.extend(self.env.signature.generics.iter().map(|generic| generic.at));
        reads.all(|at| {
            let Some(index) = own.iter().position(|own| *own == at) else {
                return false;
            };
            match &found[index] {
                Some(Argument::Constant(constant)) => {
                    !matches!(constant.value, ConstantValue::Unknown)
                        && !constant.value.names_one_of(&symbolic)
                        && !crate::constant::has_deferred_type_query(&constant.value)
                }
                Some(Argument::Type(ty)) => whole(ty) && !names_parameter(ty),
                _ => false,
            }
        })
    }

    /// The default `default` of a generic value parameter of
    /// `declaration`, declared of type `declared`, as a value of
    /// `resolved`, the type a call resolves the parameter to (GEN-13):
    /// `Ok` with it where it is one, and `Err` with what it is where it
    /// is of another type and of the one declared. `None` where that is
    /// not known, and where it is not of the type declared, which is
    /// reported where it is declared.
    pub(in crate::values) fn unfit_default(
        &self,
        default: &SourceUse,
        resolved: &Type,
        declared: &Type,
    ) -> Option<Result<ConstantValue, String>> {
        if !whole(resolved) {
            return None;
        }
        // An implied member is of no type but an enum, and of no enum
        // but one that has it (TYPE-7: "With no enum type expected,
        // `.member` rejects"): `.slow` where the call resolves `T` to an
        // `i64`, and `.medium` where it resolves it to a `Mode` with no
        // such member. Where the declared type names a parameter, it is
        // the call's to tell; otherwise it is reported where declared.
        let no_member = |fault: &Fault| matches!(fault, Fault::NoEnum | Fault::NoMember(_));
        let as_written = || -> Option<Result<ConstantValue, String>> {
            let read = self.typed_value(default.view(), None).ok()?;
            Some(Err(crate::constant::described(&read)))
        };
        let read = match self.typed_value(default.view(), Some(resolved)) {
            Ok(read) => read,
            Err(fault) if no_member(&fault) && names_parameter(declared) => return as_written(),
            Err(_) => return None,
        };
        let fits_declared = names_parameter(declared)
            || crate::constant::fit(read.clone(), Some(declared), self.env.program).is_ok();
        match crate::constant::fit(read.clone(), Some(resolved), self.env.program) {
            Ok(value) => Some(Ok(value)),
            Err(Fault::Mismatch(_)) if fits_declared => {
                Some(Err(crate::constant::described(&read)))
            }
            Err(fault) if no_member(&fault) && names_parameter(declared) => as_written(),
            Err(_) => None,
        }
    }
}
