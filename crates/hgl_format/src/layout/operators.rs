//! Operators between two operands, in expressions and in constraints.

use hgl_parser::SyntaxKind::{self, *};
use hgl_parser::{SyntaxElement, SyntaxNode, binary_tier};

use super::Layout;
use crate::document::Document;
use crate::source::parts;

/// An operator with its configuration, and the operand after it.
struct Link {
    operator: Vec<SyntaxElement>,
    operand: SyntaxElement,
}

/// `left`, and the operator and right operand, of a node that has both.
fn split(node: &SyntaxNode) -> (SyntaxElement, Link) {
    let mut parts = parts(node);
    let operand = parts.pop().expect("a right operand");
    let left = parts.remove(0);
    let operator = parts;
    (left, Link { operator, operand })
}

impl Link {
    fn kind(&self) -> SyntaxKind {
        self.operator[0].kind()
    }
}

/// True for `==`, `<` and the like. One compares two operands, and a chain
/// has none.
fn compares(operator: SyntaxKind) -> bool {
    // EXPR-21: the only identifier between binary operands is `in`.
    if operator == Ident {
        return true;
    }
    let tier = binary_tier(operator);
    [EqEq, Lt].into_iter().any(|one| binary_tier(one) == tier)
}

impl Layout {
    /// A chain of operators of one level: `a + b - c`. Where it does not
    /// fit, each operand has a line, which its operator starts.
    pub(super) fn chain(&mut self, node: &SyntaxNode) -> Document {
        let (mut left, link) = split(node);
        let operator = link.kind();
        let mut links = vec![link];
        // `a + b + c` is `(a + b) + c` in the tree. The operators of a chain
        // bind equally tight.
        while !compares(operator)
            && let Some(inner) = left.as_node().filter(|left| left.kind() == node.kind())
        {
            let (further, link) = split(inner);
            if binary_tier(link.kind()) != binary_tier(operator) {
                break;
            }
            links.push(link);
            left = further;
        }
        links.reverse();
        if let [link] = &links[..] {
            return self.pair(node.kind(), &left, link);
        }
        let mut first = self.element(&left);
        if left.kind() == node.kind() {
            first = first.indented();
        }
        let ends_in_block = links
            .last()
            .is_some_and(|last| self.is_block_in_brackets(&last.operand));
        let links: Vec<[Document; 4]> = links.iter().map(|link| self.link(link)).collect();
        let over_lines = links.iter().flatten().cloned();
        let over_lines = Document::all([first.clone(), Document::all(over_lines).indented()]);

        // Where only the last operand takes several lines, and it is a block
        // in brackets, the chain stays on the line.
        let (last, others) = links.split_last().expect("a chain has links");
        let one_line = !first.breaks() && !others.iter().flatten().any(Document::breaks);
        if ends_in_block && one_line && last[3].breaks() && !last[1].breaks() {
            let mut line = vec![first.flat()];
            for [_, operator, space, operand] in &links {
                line.extend([
                    Document::space(),
                    operator.clone(),
                    space.clone(),
                    operand.flat(),
                ]);
            }
            return Document::choice(vec![Document::all(line), over_lines.group()]);
        }
        over_lines.group()
    }

    /// The place where the line may break, the operator, a space and the
    /// operand.
    fn link(&mut self, link: &Link) -> [Document; 4] {
        [
            Document::line(),
            self.sequence(&link.operator),
            Document::space(),
            self.element(&link.operand),
        ]
    }

    /// Two operands with one operator between them.
    fn pair(&mut self, kind: SyntaxKind, left: &SyntaxElement, link: &Link) -> Document {
        let [_, operator, _, second] = self.link(link);
        let table = if matches!(link.kind(), EqEq | BangEq) && link.operator.len() == 1 {
            self.table(left, &link.operand, &operator, &second)
        } else {
            None
        };
        let (mut first, table) = match table {
            Some((ordinary, aligned)) => (ordinary, Some(aligned)),
            None => (self.element(left), None),
        };
        if left.kind() == kind {
            first = first.indented();
        }
        let beside = |first: Document, second: Document| {
            let operator = operator.clone();
            Document::all([
                first,
                Document::space(),
                operator,
                Document::space(),
                second,
            ])
        };
        let below = |first: Document, second: Document| {
            // LEX-5, EXPR-21: a line-leading `in` could start a statement.
            // Keep it and its configuration with the left operand.
            if link.kind() == Ident {
                return Document::all([
                    first,
                    Document::space(),
                    operator.clone(),
                    Document::all([Document::line_break(false), second]).indented(),
                ]);
            }
            let line = [
                Document::line_break(false),
                operator.clone(),
                Document::space(),
                second,
            ];
            Document::all([first, Document::all(line).indented()])
        };
        let plain = beside(first.clone(), second.clone());
        let second_opens = self.ends_in_brackets(&link.operand);
        let mut forms = Vec::new();
        if !plain.breaks() {
            forms.push(plain.flat());
        }
        forms.extend(table);
        if !plain.breaks() {
            forms.push(below(first.flat(), second.flat()));
        }
        if second_opens && !first.breaks() {
            forms.push(beside(first.flat(), second.clone()));
        }
        // The operator stands behind a bracket that closes a broken list.
        if second_opens || first.breaks() || self.ends_in_brackets(left) {
            forms.push(plain);
        }
        forms.push(below(first, second));
        Document::choice(forms)
    }
}
