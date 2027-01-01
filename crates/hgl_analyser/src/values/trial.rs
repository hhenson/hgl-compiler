//! A tentative reading as a value (layer 7, typing: state).
//!
//! The typing pass tries a reading to learn whether it holds: an operand as
//! one candidate's parameter, or a callback under one template (GEN-5,
//! EXPR-5, FN-17). [`Typer::trial`] runs one such reading, takes its effects
//! back, and returns what the caller asks of it. The caller holds no mark, so
//! it cannot forget to take one back.

use hgl_diagnostics::Diagnostic;

use super::typer::Typer;

/// What one tentative reading gave, after its effects were taken back.
pub(super) struct Trial<T> {
    /// What the reading returned.
    pub(super) value: T,
    /// What it reported, in order. Empty where it reported nothing. Warnings
    /// deferred until the reading is committed are not among them.
    pub(super) reports: Vec<Diagnostic>,
}

impl<'a> Typer<'a> {
    /// Runs `read` and takes back all it changed ([`Typer::take_back`]), the
    /// flow included. A spent reading limit stays reported (EXPR-5).
    ///
    /// `read` gets the reader as its argument, since a closure cannot also
    /// borrow the `self` that runs it. A `return` or `?` in it ends the
    /// reading only, so what it changed is still taken back.
    pub(super) fn trial<T>(&mut self, read: impl FnOnce(&mut Typer<'a>) -> T) -> Trial<T> {
        let mark = self.mark();
        let value = read(self);
        let reports = self.results.diagnostics.as_slice()[mark.results.diagnostics..].to_vec();
        self.take_back(mark, false);
        Trial { value, reports }
    }
}

#[cfg(test)]
mod tests {
    use hgl_diagnostics::{Category, Diagnostics};

    use crate::codes::{READING_LIMIT, TYPE_MISMATCH};
    use crate::program::LocalKind;
    use crate::types::{Scalar, Type};
    use crate::values::tables::BareReaders;

    /// EXPR-5: a trial gives its value and its reports in order, and leaves
    /// only a spent reading limit behind.
    #[test]
    fn a_trial_is_taken_back_and_keeps_its_reports() {
        let program = crate::tests::analyse_callback("module m\nconst A: i64 = 1\n");
        let module = &program.modules[0];
        let at = module.declarations[0].at;
        let readers = BareReaders::new(&program, module);
        let mut diagnostics = Diagnostics::new();
        let mut typer = readers.reader(&module.declarations[0], &mut diagnostics);

        let tried = typer.trial(|typer| {
            typer.declare("x", at, LocalKind::Let, Type::Scalar(Scalar::I64), true);
            for code in [TYPE_MISMATCH, READING_LIMIT] {
                let report = crate::error(Category::Type, code, at, code.into(), "EXPR-5");
                typer.results.diagnostics.emit(report);
            }
            typer.flow.locals().len()
        });
        let codes: Vec<_> = tried.reports.iter().map(|r| r.code.as_str()).collect();
        assert_eq!(
            (tried.value, codes),
            (1, vec![TYPE_MISMATCH, READING_LIMIT])
        );
        assert!(typer.flow.locals().is_empty());

        assert!(typer.trial(|_| ()).reports.is_empty());
        let left = typer.results.diagnostics.as_slice().iter();
        let left: Vec<_> = left.map(|r| r.code.as_str()).collect();
        assert_eq!(left, [READING_LIMIT]);
    }
}
