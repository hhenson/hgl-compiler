//! Tables of dense traces in a comparison with an `eval` (TST-4, TST-5).
//! The operator layout tries the table after the single line and before the
//! usual broken forms. The printer checks every line at its actual indent.

use hgl_parser::SyntaxElement;
use hgl_parser::SyntaxKind::*;

use super::Layout;
use super::lists::{Item, split};
use crate::document::{Document, Word, columns};
use crate::printer::{INDENT, LEAST_COLUMNS};
use crate::source::parts;

/// The brackets and cells of one trace. A short trace ends at its last
/// written cell, even where another row has more columns.
struct Row {
    open: Document,
    cells: Vec<Document>,
    commas: Vec<Document>,
    close: Document,
}

impl Row {
    fn aligned(&self, widths: &[usize]) -> Document {
        let mut line = vec![self.open.clone()];
        for (index, cell) in self.cells.iter().enumerate() {
            if index > 0 {
                line.extend([self.commas[index - 1].clone(), Document::space()]);
            }
            let width = cell.width().expect("a cell has one line");
            line.extend([padding(widths[index] - width), cell.clone()]);
        }
        line.push(self.close.clone());
        Document::all(line)
    }
}

/// Extra spaces beside a label or a cell, beyond the usual single space.
fn padding(count: usize) -> Document {
    if count == 0 {
        return Document::empty();
    }
    Document::word(Word {
        text: " ".repeat(count),
        ..Word::default()
    })
}

impl Layout {
    /// The ordinary left operand and the aligned comparison, if there is
    /// a table. Build the argument documents once, including any nested eval.
    pub(super) fn table(
        &mut self,
        left: &SyntaxElement,
        right: &SyntaxElement,
        operator: &Document,
        expected: &Document,
    ) -> Option<(Document, Document)> {
        if left.kind() != EvalExpr || right.kind() != SequenceExpr {
            return None;
        }
        let mut head = parts(left.as_node()?);
        let call = head.pop()?;
        let mut target = parts(call.as_node()?);
        let arguments = target.pop()?.into_node()?;
        if arguments.kind() != ArgList {
            return None;
        }
        let args = parts(&arguments);
        let open = self.source.first(args.first()?);
        let close = self.source.first(args.last()?);
        if self.source.has_comment(self.source.first(left), open)
            || self.source.has_comment(close, self.source.first(right))
        {
            return None;
        }
        let items = split(self, &args[1..args.len() - 1]);
        let mut inputs = Vec::new();
        let mut label = 0;
        for item in &items {
            let arg = item.parts.first()?.as_node()?;
            if arg.kind() != Arg {
                return None;
            }
            let arg = parts(arg);
            let value = arg.last()?;
            if value.kind() != SequenceExpr {
                inputs.push(None);
                continue;
            }
            // Every input trace must fit the columns. A scalar argument
            // keeps its usual layout and does not set the label width.
            let first = self.source.first(arg.first()?);
            if self.source.has_comment(first, self.source.first(value)) {
                return None;
            }
            if arg.len() == 3 {
                label = label.max(columns(&self.source.tokens[first].written.text()));
            }
            inputs.push(Some(self.row(value)?));
        }
        let result = self.row(right);
        let rows = inputs.iter().flatten().chain(result.iter());
        let mut widths = Vec::new();
        let mut count = 0;
        for row in rows {
            count += 1;
            for (index, cell) in row.cells.iter().enumerate() {
                let width = cell.width()?;
                if index == widths.len() {
                    widths.push(width);
                } else {
                    widths[index] = widths[index].max(width);
                }
            }
        }
        if count < 2 || widths.len() < 3 {
            return None;
        }
        // Even the longest row alone must fit. Check before allocating
        // padding for every cell of a potentially very wide table.
        let trace_width = widths.iter().sum::<usize>() + 2 * widths.len();
        if trace_width > self.width.max(LEAST_COLUMNS) {
            return None;
        }

        let head = Document::all([
            self.sequence(&head),
            self.gap(self.source.first(&call)),
            self.sequence(&target),
        ]);
        let list = self.list_documents(open, close, &items);
        let lines: Vec<_> = items
            .iter()
            .zip(&inputs)
            .zip(&list.items)
            .map(|((item, row), ordinary)| match row {
                Some(row) => self.input_line(item, row, label, &widths),
                None => ordinary.clone(),
            })
            .collect();
        let comma = if items.last()?.comma.is_none() {
            Document::last_comma()
        } else {
            Document::empty()
        };
        let body = Document::all([
            self.item_lines(&items, &lines),
            comma,
            self.comments_in_list(close),
        ]);
        let aligned = list.around(body).broken();
        let ordinary = self.finish_list(&arguments, open, close, &items, list);
        let ordinary = Document::all([head.clone(), ordinary]);

        let result = match result {
            Some(row) => {
                // The inputs start one indent deeper. The closing `) ==`
                // takes four columns before the space and the result.
                let extra = (INDENT + label + 2).saturating_sub(5);
                Document::all([padding(extra), row.aligned(&widths)])
            }
            None => expected.clone(),
        };
        let table = Document::all([
            head,
            aligned,
            Document::space(),
            operator.clone(),
            Document::space(),
            result,
        ]);
        Some((ordinary, table))
    }

    /// A name, literal or `_` in every position. Comments and blank lines
    /// within a trace, and a comma after its last cell, keep the usual list.
    fn row(&mut self, trace: &SyntaxElement) -> Option<Row> {
        let first = self.source.first(trace);
        let last = self.source.last(trace);
        if self.source.has_comment(first, last) {
            return None;
        }
        let parts = parts(trace.as_node()?);
        let mut cells = Vec::new();
        let mut commas = Vec::new();
        for part in &parts[1..parts.len() - 1] {
            let index = self.source.first(part);
            if part.kind() == Comma {
                commas.push(self.token(index));
            } else {
                if !self.is_name_or_literal(part)
                    || self.source.tokens[index].written.breaks.len() > 1
                {
                    return None;
                }
                let cell = self.element(part);
                cell.width()?;
                cells.push(cell);
            }
        }
        if !cells.is_empty() && cells.len() != commas.len() + 1 {
            return None;
        }
        Some(Row {
            open: self.bare_token(first),
            cells,
            commas,
            close: self.bare_token(last),
        })
    }

    /// The comments above a row stand with its label. A comment after the
    /// row stays with the token it followed, on either side of the comma.
    fn input_line(&mut self, item: &Item, row: &Row, label: usize, widths: &[usize]) -> Document {
        let arg = parts(item.parts[0].as_node().expect("an argument"));
        let first = self.source.first(&arg[0]);
        let mut line = vec![self.comments_before(first)];
        if arg.len() == 3 {
            let name = self.bare_token(first);
            let width = name.width().expect("a label has one line");
            line.extend([
                name,
                self.token(self.source.first(&arg[1])),
                Document::space(),
                padding(label - width),
            ]);
        } else {
            line.push(padding(label + 2));
        }
        line.push(row.aligned(widths));
        if let Some(comma) = item.comma {
            line.extend([self.gap(comma), self.token(comma)]);
        }
        Document::all(line)
    }
}
