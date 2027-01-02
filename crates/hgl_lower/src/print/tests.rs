//! The statements of a test in lowering's printed form (TST-3). A
//! recording names the run printed below the list by its source place.

use hgl_diagnostics::Location;

use super::{INDENT, Line, Printer, at};
use crate::runs::{Other, Runs, Side, TestPlan, TestStatement};

impl Printer<'_> {
    /// Print the test in execution order, including blocks of `raises`.
    pub(super) fn test_statements(
        &self,
        out: &mut String,
        runs: &Runs,
        module: usize,
        test: usize,
    ) {
        if let Some(plan) = runs.test(module, test) {
            self.test_block(out, plan, &plan.statements, INDENT);
        }
    }

    fn test_block(&self, out: &mut String, plan: &TestPlan, block: &[Location], indent: usize) {
        for &place in block {
            let mut line = Line::default();
            let statement = plan.statement(place).expect("a planned statement");
            let action = match statement {
                TestStatement::Bare => "bare".to_string(),
                TestStatement::Let { local, value } => {
                    let written = match value {
                        Some(side) => self.side(&mut line, side),
                        None => "value expression".to_string(),
                    };
                    format!("let {} = {written}", self.local(*local))
                }
                TestStatement::Compare {
                    left,
                    within,
                    right,
                    negated,
                } => {
                    let left = self.side(&mut line, left);
                    let right = self.side(&mut line, right);
                    let op = if *negated { "!=" } else { "==" };
                    if !within.is_empty() {
                        line.text = format!("{} assert {left} {op} {right} within", at(place));
                        self.flush(out, indent, line);
                        for (option, value) in within {
                            out.push_str(&" ".repeat(indent + INDENT));
                            out.push_str(option.name());
                            out.push(' ');
                            self.site(out, value, indent + 2 * INDENT, true);
                        }
                        continue;
                    }
                    format!("assert {left} {op} {right}")
                }
                TestStatement::Assert { holds } => {
                    line.text = format!("{} assert", at(place));
                    self.flush(out, indent, line);
                    out.push_str(&" ".repeat(indent + INDENT));
                    self.site(out, holds, indent + 2 * INDENT, true);
                    continue;
                }
                TestStatement::Raises { code, .. } => format!("raises {code:?}"),
                TestStatement::Configure { local, .. } => {
                    format!("configure {}", self.local(*local))
                }
                TestStatement::Code(_) => "other value statement".to_string(),
                TestStatement::Other(reason) => match reason {
                    Other::Bind => "other bind",
                    Other::Value(_) => "other value statement",
                }
                .to_string(),
            };
            line.text = format!("{} {action}", at(place));
            self.flush(out, indent, line);
            if let TestStatement::Raises { body, .. } = statement {
                self.test_block(out, plan, body, indent + INDENT);
            }
        }
    }

    fn side(&self, line: &mut Line, side: &Side) -> String {
        match side {
            Side::Eval(place) => format!("run {}", at(*place)),
            Side::Local(local) => self.local(*local),
            Side::Cells {
                at: place,
                ty,
                cells,
            } => {
                format!(
                    "cells {} {} {}",
                    self.ty(ty),
                    line.payload("cells", cells),
                    at(*place)
                )
            }
        }
    }
}
