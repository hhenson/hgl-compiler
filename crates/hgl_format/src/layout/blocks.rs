//! Blocks and what has them: the bodies of declarations, `if`, `switch` and
//! the loops, and the blank lines between what stands in a block or a file.

use hgl_parser::SyntaxKind::{self, *};
use hgl_parser::{SyntaxElement, SyntaxNode};

use super::{Blank, Layout};
use crate::document::Document;
use crate::printer::INDENT;
use crate::source::parts;

/// The two forms of a block. They share the documents of its statements, so
/// that a statement in nested blocks is laid out once.
pub(super) struct BlockForms {
    pub(super) over_lines: Document,
    /// `{ return a }`, where the author wrote it so. It may still not fit.
    pub(super) on_one_line: Option<Document>,
}

impl BlockForms {
    /// The form for a block that stands alone: as the author wrote it,
    /// where it fits.
    pub(super) fn in_place(self) -> Document {
        self.on_one_line.unwrap_or(self.over_lines)
    }
}

/// A condition and its block, or `else` and its block.
struct Arm {
    head: Document,
    block: BlockForms,
}

impl Layout {
    /// Statements, members or declarations, each after a line break.
    pub(super) fn items(&mut self, items: &[SyntaxElement]) -> Vec<Document> {
        let mut all: Vec<Document> = Vec::new();
        let mut above: Option<Neighbour> = None;
        for item in items {
            if item.kind() == Semicolon {
                // Of `inject out;` in the contract of a native function.
                all.push(self.element(item));
                continue;
            }
            let first = self.source.first(item);
            let document = self.item(item);
            let this = Neighbour {
                kind: item.kind(),
                is_short: self.is_short(first, &document),
                in_application: is_of_application(item),
                ends_in_comma: self.ends_in_comma(item),
            };
            let blank = above.map_or(Blank::Kept, |above| blank_between(above, this));
            all.push(self.start_of_item(first, blank));
            all.push(document);
            above = Some(this);
        }
        all
    }

    /// True for an `inject` with a comma after its last name.
    fn ends_in_comma(&self, item: &SyntaxElement) -> bool {
        let last = self.source.last(item);
        self.source.tokens[last].written.kind() == Comma
    }

    /// True for a definition of one line with no documentation comment. A
    /// group of these may stand together, so the author's blank lines stay.
    fn is_short(&self, first: usize, document: &Document) -> bool {
        let comments = &self.source.tokens[first].before;
        let documented = comments.iter().any(|one| one.written.kind() == DocComment);
        let width = document.width();
        !documented && width.is_some_and(|width| self.level * INDENT + width <= self.width)
    }

    /// The forms of what stands in braces, an item a line. `parts` are the
    /// braces and what is between them.
    fn braces(&mut self, parts: &[SyntaxElement]) -> BlockForms {
        let open = self.source.first(&parts[0]);
        let close = self.source.last(&parts[parts.len() - 1]);
        let items = &parts[1..parts.len() - 1];
        self.level += 1;
        let mut inside = self.items(items);
        self.level -= 1;
        let one_line = !self.is_over_lines(open, close, item_count(items));
        // The same without the line break before it.
        let only = inside.get(1..).map(|only| {
            let comments = self.comments_before(open + 1);
            Document::all([comments, Document::all(only.to_vec())])
        });
        inside.push(self.comments_at_end(close));
        let (open, close) = (self.token(open), self.bare_token(close));
        let inside = Document::all(inside);
        if inside.is_empty() {
            let empty = Document::all([open, close]);
            return BlockForms {
                on_one_line: (!empty.breaks()).then(|| empty.clone()),
                over_lines: empty,
            };
        }
        let on_one_line = only.filter(|_| one_line).map(|item| {
            Document::all([
                open.clone(),
                Document::all([Document::line(), item]).indented(),
                Document::line(),
                close.clone(),
            ])
        });
        let over_lines =
            Document::all([open, inside.indented(), Document::line_break(false), close]);
        BlockForms {
            on_one_line: on_one_line.filter(|one| !one.breaks()).map(Document::group),
            over_lines: over_lines.broken(),
        }
    }

    /// True where the braces `open` and `close` hold several items, or the
    /// author gave the one a line of its own.
    pub(super) fn is_over_lines(&self, open: usize, close: usize, items: usize) -> bool {
        let tokens = &self.source.tokens;
        let inside = &tokens[open + 1];
        items > 1
            || tokens[open].after.is_some()
            || !tokens[close].before.is_empty()
            || items == 1
                && (inside.written.starts_line()
                    || inside.before.iter().any(|one| one.written.starts_line()))
    }

    pub(super) fn block(&mut self, block: &SyntaxNode) -> BlockForms {
        self.braces(&parts(block))
    }

    /// A declaration whose braces hold members, with no comma between them.
    pub(super) fn members(&mut self, node: &SyntaxNode) -> Document {
        let all = parts(node);
        let Some(open) = all.iter().position(|part| part.kind() == LBrace) else {
            return self.sequence(&all);
        };
        let forms = self.braces(&all[open..]);
        // An unnamed context holds declarations, which stand on their own.
        let body = if node.kind() == TestContext {
            forms.over_lines
        } else {
            forms.in_place()
        };
        if open == 0 {
            return body;
        }
        let head = self.sequence(&all[..open]);
        Document::all([head, Document::before_body(), body])
    }

    /// `for`, `while`, `when`, `start`, `stop` and `raises(…)`, each with a
    /// block where it has one.
    pub(super) fn headed_block(&mut self, parts: &[SyntaxElement]) -> Document {
        let (last, head) = parts.split_last().expect("a statement has a word");
        let Some(block) = last.as_node().filter(|last| last.kind() == Block) else {
            return self.sequence(parts);
        };
        let head = self.sequence(head);
        let block = self.block(block).in_place();
        Document::all([head, Document::before_body(), block])
    }

    /// `switch`: its labels are indented, each on a line of its own (CTRL-6).
    pub(super) fn switch(&mut self, parts: &[SyntaxElement]) -> Document {
        let Some(open) = parts.iter().position(|part| part.kind() == LBrace) else {
            return self.sequence(parts);
        };
        let head = self.sequence(&parts[..open]);
        let cases = self.braces(&parts[open..]).over_lines;
        Document::all([head, Document::before_body(), cases])
    }

    /// A label of a `switch` and its statements. One that fits stands beside
    /// the label.
    pub(super) fn case(&mut self, parts: &[SyntaxElement]) -> Document {
        let colon = parts.iter().position(|part| part.kind() == Colon);
        let (label, statements) = parts.split_at(colon.map_or(parts.len(), |colon| colon + 1));
        let label = self.sequence(label);
        let Some(statement) = statements.first() else {
            return label;
        };
        self.level += 1;
        let mut all = self.items(statements);
        self.level -= 1;
        let first = self.source.first(statement);
        if statements.len() == 1 && self.source.tokens[first].before.is_empty() {
            all[0] = Document::line();
        }
        Document::all([label, Document::all(all).indented()]).group()
    }

    /// `if` with its `else if` and `else`.
    pub(super) fn if_else(&mut self, node: &SyntaxNode) -> Document {
        let is_statement = node.parent().is_some_and(|node| node.kind() == ExprStmt);
        let mut arms = self.arms(node);
        if arms.len() == 1 {
            let Arm { head, block } = arms.remove(0);
            return Document::all([head, Document::before_body(), block.in_place()]);
        }
        let over_lines = arms.iter().map(|arm| arm.with(&arm.block.over_lines));
        let over_lines = joined(over_lines, &Document::space());
        let one_line: Option<Vec<Document>> = arms
            .iter()
            .map(|arm| {
                let block = arm.block.on_one_line.as_ref()?;
                Some(arm.with(block)).filter(|arm| !arm.breaks())
            })
            .collect();
        // If one arm takes several lines, all do.
        let Some(one_line) = one_line else {
            return over_lines;
        };
        let flat = || one_line.iter().map(Document::flat);
        let ladder = if is_statement {
            joined(flat(), &Document::line_break(false))
        } else {
            let further = flat().skip(1);
            let further = further.flat_map(|arm| [Document::line_break(false), arm]);
            Document::all([one_line[0].flat(), Document::all(further).indented()])
        };
        let ladder = ladder.broken();
        let line = joined(one_line.iter().cloned(), &Document::space()).flat();
        Document::choice(match (is_statement, arms.len() > 2) {
            (true, true) => vec![ladder, over_lines],
            (false, false) => vec![line, over_lines],
            _ => vec![line, ladder, over_lines],
        })
    }

    /// The arms of an `if`. Each `else if` nests in the one before it.
    fn arms(&mut self, node: &SyntaxNode) -> Vec<Arm> {
        let mut arms = Vec::new();
        let mut before = Document::empty();
        let mut rest = parts(node);
        loop {
            let is_block = |part: &SyntaxElement| part.kind() == Block;
            let block = rest.iter().position(is_block).expect("an `if` has a block");
            let head = Document::all([before, self.sequence(&rest[..block])]);
            arms.push(self.arm(head, &rest[block]));
            let [word, other] = &rest[block + 1..] else {
                return arms;
            };
            let word = self.element(word);
            match other.as_node() {
                Some(other) if other.kind() == IfExpr => {
                    before = Document::all([word, Document::space()]);
                    rest = parts(other);
                }
                _ => {
                    arms.push(self.arm(word, other));
                    return arms;
                }
            }
        }
    }

    fn arm(&mut self, head: Document, block: &SyntaxElement) -> Arm {
        let block = block.as_node().expect("a block is a node");
        Arm {
            head,
            block: self.block(block),
        }
    }
}

impl Arm {
    fn with(&self, block: &Document) -> Document {
        Document::all([self.head.clone(), Document::before_body(), block.clone()])
    }
}

/// The number of items in braces. The `;` after one is none.
pub(super) fn item_count(parts: &[SyntaxElement]) -> usize {
    parts.iter().filter(|part| part.kind() != Semicolon).count()
}

/// The documents with `between` them.
fn joined(all: impl Iterator<Item = Document>, between: &Document) -> Document {
    let mut out = Vec::new();
    for document in all {
        if !out.is_empty() {
            out.push(between.clone());
        }
        out.push(document);
    }
    Document::all(out)
}

/// What the blank lines between two items depend on.
#[derive(Clone, Copy)]
struct Neighbour {
    kind: SyntaxKind,
    is_short: bool,
    in_application: bool,
    ends_in_comma: bool,
}

/// True for a statement that an application may have (UNIT-14): `bind`,
/// `run`, `inject` or a call. A line break ends each. The parser reads any
/// other statement too, for the analyser to refuse, and there a blank line
/// may be what ends it: a lone `bind` above a name (LEX-5).
fn is_of_application(item: &SyntaxElement) -> bool {
    let Some(node) = item.as_node() else {
        return false;
    };
    // A test's `bind` lines are no application's.
    let in_file = node.parent().is_some_and(|node| node.kind() == SourceFile);
    let is_call = |inner: &SyntaxNode| {
        let call = inner.first_child().filter(|_| inner.kind() == ExprStmt);
        call.filter(|call| call.kind() == CallExpr)
            .and_then(|call| call.first_child())
            .is_some_and(|named| named.kind() == NameExpr)
    };
    in_file
        && match node.kind() {
            BindStmt | RunStmt => true,
            StoreStmt => node
                .first_child()
                .is_some_and(|inner| inner.kind() == InjectDecl || is_call(&inner)),
            _ => false,
        }
}

/// The rule for the blank lines between two items (SDOC-5).
fn blank_between(above: Neighbour, below: Neighbour) -> Blank {
    let kinds = [above.kind, below.kind];
    if kinds.into_iter().all(is_definition) {
        return if above.is_short && below.is_short {
            Blank::Kept
        } else {
            Blank::Added
        };
    }
    // LEX-6: after a comma, an `inject` list takes a name on the next line,
    // and `bind`, `run` and a call begin with one. The blank line ends it.
    let in_application = above.in_application && below.in_application;
    if kinds == [UseDecl; 2] || in_application && !above.ends_in_comma {
        return Blank::Removed;
    }
    Blank::Kept
}

/// The definitions that SDOC-5 separates by a blank line.
fn is_definition(kind: SyntaxKind) -> bool {
    matches!(
        kind,
        AdaptorDecl
            | ConstantDecl
            | EnumDecl
            | ErrorCodesDecl
            | FnDecl
            | InstantiateDecl
            | InterfaceDecl
            | NativeAdaptorDecl
            | NativeFnDecl
            | NativeTypeDecl
            | OperatorDecl
            | StructDecl
            | TestContext
            | TestDecl
    )
}
