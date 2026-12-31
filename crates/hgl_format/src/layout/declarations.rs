//! Declarations: a signature, its clauses and its body.

use hgl_parser::SyntaxKind::*;
use hgl_parser::{SyntaxElement, SyntaxNode};

use super::Layout;
use crate::document::Document;
use crate::source::parts;

impl Layout {
    /// A declaration with a signature. Below a clause, which has a line of
    /// its own (SDOC-5), the body starts a line too.
    pub(super) fn declaration(&mut self, node: &SyntaxNode) -> Document {
        let parts = parts(node);
        let mut all = Vec::new();
        let mut has_clause = false;
        // The first part of a line needs no space before it.
        let mut starts_line = true;
        let mut index = 0;
        while let Some(part) = parts.get(index) {
            index += 1;
            match part.kind() {
                WarningAnnotation | TimeoutAnnotation => {
                    all.extend([self.element(part), Document::line_break(false)]);
                    starts_line = true;
                    continue;
                }
                RequiresClause | ExpectClause | OperatorProperties => {
                    has_clause = true;
                    let clause = [Document::line_break(false), self.element(part)];
                    all.push(Document::all(clause).indented());
                }
                ServesClause => {
                    let clause = [Document::line(), self.element(part)];
                    all.push(Document::all(clause).indented().group());
                }
                Block | NativeContractBody => {
                    all.push(if has_clause {
                        Document::line_break(false)
                    } else {
                        Document::before_body()
                    });
                    all.push(self.element(part));
                }
                ArrowBody => all.push(self.arrow_body(part, has_clause)),
                ConfigParamList
                    if parts
                        .get(index)
                        .is_some_and(|next| next.kind() == ParamList) =>
                {
                    all.push(self.settings_and_parameters(part, &parts[index]));
                    index += 1;
                }
                _ => {
                    if !starts_line {
                        all.push(self.gap(self.source.first(part)));
                    }
                    all.push(self.element(part));
                }
            }
            starts_line = false;
        }
        Document::all(all)
    }

    /// `{settings}(parameters)`: where they do not fit, the settings break
    /// first.
    fn settings_and_parameters(
        &mut self,
        settings: &SyntaxElement,
        parameters: &SyntaxElement,
    ) -> Document {
        let (settings, parameters) = (self.element(settings), self.element(parameters));
        if settings.breaks() || parameters.breaks() {
            return Document::all([settings, parameters]);
        }
        let both = |left: Document, right: Document| Document::all([left, right]);
        Document::choice(vec![
            both(settings.flat(), parameters.flat()),
            both(settings.opened(), parameters.flat()),
            both(settings.flat(), parameters.opened()),
            both(settings.opened(), parameters.opened()),
        ])
    }

    /// `=>` and the value. A line break that the author wrote after `=>`
    /// stays, except below a clause.
    fn arrow_body(&mut self, body: &SyntaxElement, has_clause: bool) -> Document {
        let parts = parts(body.as_node().expect("a body is a node"));
        let [arrow, value] = &parts[..] else {
            return self.element(body);
        };
        let first = self.source.first(value);
        let below = self.source.tokens[first].written.starts_line();
        let ends_in_brackets = self.ends_in_brackets(value);
        let (arrow, value) = (self.element(arrow), self.element(value));
        if has_clause {
            let line = [Document::line_break(false), arrow, Document::space(), value];
            return Document::all(line).indented();
        }
        let on_next_line =
            |value: Document| Document::all([Document::line_break(false), value]).indented();
        let beside = |value: Document| Document::all([Document::space(), value]);
        let mut forms = Vec::new();
        if !value.breaks() {
            if !below {
                forms.push(beside(value.flat()));
            }
            forms.push(on_next_line(value.flat()));
        }
        if ends_in_brackets && !(below && value.breaks()) {
            forms.push(beside(value.clone()));
        }
        forms.push(on_next_line(value));
        Document::all([Document::space(), arrow, Document::choice(forms)])
    }

    /// A word and names with commas between them, as `inject out, clock`.
    /// The names that do not fit go to further lines.
    pub(super) fn names(&mut self, parts: &[SyntaxElement]) -> Document {
        let comma = parts.iter().position(|part| part.kind() == Comma);
        let (line, further) = parts.split_at(comma.map_or(parts.len(), |comma| comma + 1));
        let mut rest = Vec::new();
        let mut after_comma = true;
        for part in further {
            if after_comma {
                rest.push(Document::line());
            } else {
                rest.push(self.gap(self.source.first(part)));
            }
            rest.push(self.element(part));
            after_comma = part.kind() == Comma;
        }
        let line = self.sequence(line);
        Document::all([line, Document::all(rest).indented()]).group()
    }
}
