//! Lists: items between brackets, with commas between them.

use hgl_parser::SyntaxKind::*;
use hgl_parser::{SyntaxElement, SyntaxNode, allows_last_comma};

use super::shapes::{has_label, has_last_comma};
use super::{Blank, Layout, comment_word};
use crate::document::Document;
use crate::source::parts;
use crate::tokens::{is_closer, is_opener, is_padded};

/// An item of a list, and the comma after it if there is one.
pub(super) struct Item {
    /// The tokens and nodes before the comma.
    pub(super) parts: Vec<SyntaxElement>,
    /// The place of the comma in the source.
    pub(super) comma: Option<usize>,
}

impl Item {
    /// The item where it is a single node or token, as nearly all are.
    fn only_part(&self) -> Option<&SyntaxElement> {
        let [part] = &self.parts[..] else {
            return None;
        };
        Some(part)
    }
}

/// A list whose brackets and items have their documents.
pub(super) struct List {
    open: Document,
    /// The items with their commas. The last has none where the source has
    /// none.
    pub(super) items: Vec<Document>,
    close: Document,
    /// What stands inside each bracket: a line break or nothing where the
    /// list is broken, a space or nothing where it is not.
    edge: Document,
}

impl List {
    /// The brackets around `inside`, which starts a line of its own.
    fn around(&self, inside: Document) -> Document {
        Document::all([
            self.open.clone(),
            Document::all([self.edge.clone(), inside]).indented(),
            self.edge.clone(),
            self.close.clone(),
        ])
    }
}

/// The items between two brackets.
pub(super) fn split(layout: &Layout, inside: &[SyntaxElement]) -> Vec<Item> {
    let mut items = Vec::new();
    let mut parts = Vec::new();
    for part in inside {
        if part.kind() == Comma {
            items.push(Item {
                parts: std::mem::take(&mut parts),
                comma: Some(layout.source.first(part)),
            });
        } else {
            parts.push(part.clone());
        }
    }
    if !parts.is_empty() {
        items.push(Item { parts, comma: None });
    }
    items
}

impl Layout {
    /// A node with a list, and what stands before and after its brackets.
    pub(super) fn list(&mut self, node: &SyntaxNode) -> Document {
        let parts = parts(node);
        // `properties<i64> { … }` has other brackets before those of its list.
        let in_braces = matches!(
            node.kind(),
            ConstraintAny | ConstraintEach | EnumDecl | ErrorCodesDecl | OperatorProperties
        );
        let opens = |part: &SyntaxElement| {
            let token = part.as_token();
            token.is_some_and(|token| is_opener(token) && (!in_braces || token.kind() == LBrace))
        };
        let closes = |part: &SyntaxElement| part.as_token().is_some_and(is_closer);
        let (Some(open), Some(close)) =
            (parts.iter().position(opens), parts.iter().rposition(closes))
        else {
            return self.sequence(&parts);
        };
        let mut all = vec![self.sequence(&parts[..open])];
        if open > 0 {
            all.push(self.gap(self.source.first(&parts[open])));
        }
        all.push(self.brackets(node, &parts[open..=close]));
        if let Some(next) = parts.get(close + 1) {
            all.push(self.gap(self.source.first(next)));
            all.push(self.sequence(&parts[close + 1..]));
        }
        Document::all(all)
    }

    /// The list of `node`, whose brackets are the first and last of `parts`.
    fn brackets(&mut self, node: &SyntaxNode, parts: &[SyntaxElement]) -> Document {
        let (open, close) = (
            self.source.first(&parts[0]),
            self.source.first(&parts[parts.len() - 1]),
        );
        let items = split(self, &parts[1..parts.len() - 1]);
        if items.iter().all(|item| item.parts.is_empty()) {
            return self.empty_list(open, close);
        }
        let list = self.list_documents(open, close, &items);
        self.finish_list(node, open, close, &items, list)
    }

    /// Brackets and items shared by the ordinary list and a table.
    pub(super) fn list_documents(&mut self, open: usize, close: usize, items: &[Item]) -> List {
        let padded = is_padded(&self.source.tokens[open].written.token);
        List {
            open: self.token(open),
            items: items.iter().map(|item| self.list_item(item)).collect(),
            close: self.bare_token(close),
            edge: if padded {
                Document::line()
            } else {
                Document::soft_line()
            },
        }
    }

    /// The ordinary forms of a nonempty list.
    pub(super) fn finish_list(
        &self,
        node: &SyntaxNode,
        open: usize,
        close: usize,
        items: &[Item],
        mut list: List,
    ) -> Document {
        let padded = is_padded(&self.source.tokens[open].written.token);
        let keeps_lines = has_last_comma(node);
        let may_join = !keeps_lines && !padded && self.source.tokens[close].before.is_empty();
        if may_join && self.is_shared(items, open, close) {
            return Document::all([list.open, list.items.remove(0), list.close]);
        }
        if may_join && self.is_filled(items, open, close) {
            let fill = |item: &Document| Document::fill(item.width().unwrap_or(0));
            let items = list.items.iter().enumerate();
            let filled = items.flat_map(|(index, item)| {
                let before = (index > 0).then(|| fill(item));
                before.into_iter().chain([item.clone()])
            });
            return list.around(Document::all(filled)).group();
        }
        let (lines, body) = self.list_lines(node, close, items, &list, &list.items);
        if keeps_lines {
            return lines.broken();
        }
        if may_join && let Some(block) = self.block_among(items, open, close, &list) {
            let line = Document::all([list.open, joined(&list.items, block), list.close]);
            return Document::choice(vec![line, lines.broken()]);
        }
        let has_labels = items
            .iter()
            .any(|item| item.only_part().is_none_or(has_label));
        if may_join && items.len() > 1 && !has_labels && !lines.breaks() {
            // All together on one line below the bracket.
            let together = list.around(body.flat()).broken();
            return Document::choice(vec![lines.flat(), together, lines.broken()]);
        }
        lines.group()
    }

    /// The list with one item per line, and its body for the form that
    /// joins the items on a line below the opening bracket.
    pub(super) fn list_lines(
        &self,
        node: &SyntaxNode,
        close: usize,
        items: &[Item],
        list: &List,
        documents: &[Document],
    ) -> (Document, Document) {
        let has_comma = items.last().is_some_and(|last| last.comma.is_some());
        let comma = if has_comma || !self.may_add_comma(node) {
            Document::empty()
        } else {
            Document::last_comma()
        };
        let body = Document::all([
            self.item_lines(items, documents),
            comma,
            self.comments_in_list(close),
        ]);
        (list.around(body.clone()), body)
    }

    /// `[]`, `()` or `{,}`.
    fn empty_list(&mut self, open: usize, close: usize) -> Document {
        let mut all = vec![self.token(open)];
        all.extend((open + 1..close).map(|comma| self.token(comma)));
        let comments = self.comments_in_list(close);
        if comments.breaks() {
            all.extend([comments.indented(), Document::line_break(false)]);
        } else {
            all.push(comments);
        }
        all.push(self.bare_token(close));
        Document::all(all)
    }

    /// An item with its comma. The comments before it stand above it.
    fn list_item(&mut self, item: &Item) -> Document {
        let mut all = Vec::new();
        if let (Some(from), Some(to)) = (item.parts.first(), item.parts.last()) {
            let (first, last) = (self.source.first(from), self.source.last(to));
            all.push(self.comments_before(first));
            self.placed[first] = true;
            let is_member = matches!(from.kind(), EnumMember | ErrorCode);
            all.push(if is_member && self.is_format_off(first) {
                self.verbatim(first, last)
            } else {
                self.sequence(&item.parts)
            });
        }
        if let Some(comma) = item.comma {
            all.extend([self.gap(comma), self.token(comma)]);
        }
        Document::all(all)
    }

    /// The items, a line each where the list is broken. A blank line of the
    /// author stays between two.
    fn item_lines(&self, items: &[Item], documents: &[Document]) -> Document {
        let mut all = Vec::new();
        for (item, document) in items.iter().zip(documents) {
            if !all.is_empty() {
                all.push(if self.follows_blank(item) {
                    Document::line_break(true)
                } else {
                    Document::line()
                });
            }
            all.push(document.clone());
        }
        Document::all(all)
    }

    /// True where the author left a blank line above an item.
    fn follows_blank(&self, item: &Item) -> bool {
        let first = item.parts.first().map(|part| self.source.first(part));
        first.is_some_and(|first| self.blanks(first, Blank::Kept)[0])
    }

    /// The comments before the closing bracket. One that shares the line of
    /// the last item stays there.
    fn comments_in_list(&self, close: usize) -> Document {
        let token = &self.source.tokens[close];
        let own_line = token
            .before
            .iter()
            .any(|one| one.written.starts_line() || !one.inline);
        if own_line || token.before.is_empty() {
            return self.comments_at_end(close);
        }
        let mut all = Vec::new();
        for comment in &token.before {
            all.push(if all.is_empty() {
                self.gap(close)
            } else {
                Document::space()
            });
            all.push(Document::word(comment_word(comment)));
        }
        Document::all(all)
    }

    /// `[for item in items: value]`. Where it does not fit, the value has a
    /// line of its own. A block breaks itself.
    pub(super) fn comprehension(&mut self, parts: &[SyntaxElement]) -> Document {
        let colon = parts.iter().position(|part| part.kind() == Colon);
        let (Some(colon), Some((close, _))) = (colon, parts.split_last()) else {
            return self.sequence(parts);
        };
        let value = &parts[colon + 1..parts.len() - 1];
        let is_block = value.first().is_some_and(|value| value.kind() == Block);
        let close = self.source.first(close);
        let head = self.sequence(&parts[..=colon]);
        let value = self.sequence(value);
        if is_block {
            return Document::all([head, Document::space(), value, self.token(close)]);
        }
        Document::all([
            head,
            Document::all([Document::line(), value]).indented(),
            Document::soft_line(),
            self.token(close),
        ])
        .group()
    }

    /// GEN-14: a comma would settle whether `a<b>(c)` constructs or
    /// compares.
    fn may_add_comma(&self, node: &SyntaxNode) -> bool {
        // SVC-2, SVC-51: interface inputs end at the last parameter.
        // FN-18 still permits a comma in the configuration before them.
        allows_last_comma(node.kind())
            && !node.parent().is_some_and(|parent| {
                parent.kind() == UndecidedConstructor
                    || node.kind() == ParamList && parent.kind() == InterfaceDecl
            })
    }

    /// `f([…])`: an only item that is a list or a block shares the brackets.
    fn is_shared(&self, items: &[Item], open: usize, close: usize) -> bool {
        let tokens = &self.source.tokens;
        let commented = tokens[open].after.is_some()
            || tokens[close - 1].after.is_some()
            || !tokens[open + 1].before.is_empty();
        let [item] = items else {
            return false;
        };
        let only = item.only_part().filter(|_| item.comma.is_none());
        !commented && only.is_some_and(|only| self.shares_brackets(only))
    }

    /// Names and literals fill the lines.
    fn is_filled(&self, items: &[Item], open: usize, close: usize) -> bool {
        let is_short = |item: &Item| {
            let part = item.only_part();
            part.is_some_and(|part| self.is_name_or_literal(part))
        };
        // A blank line of the author between two items stays.
        let blank = items.iter().skip(1).any(|item| self.follows_blank(item));
        let commented = self.source.has_comment(open, close);
        items.len() > 1 && items.iter().all(is_short) && !commented && !blank
    }

    /// The one of several items that takes lines, where it is a function or a
    /// block: then only that item is broken.
    fn block_among(&self, items: &[Item], open: usize, close: usize, list: &List) -> Option<usize> {
        let mut breaking = (0..items.len()).filter(|index| list.items[*index].breaks());
        let (Some(index), None) = (breaking.next(), breaking.next()) else {
            return None;
        };
        let last = items[index].parts.last()?;
        let from = self.source.first(&items[index].parts[0]);
        let to = self.source.last(last);
        let commented = self.source.has_comment(open, from) || self.source.has_comment(to, close);
        // A blank line of the author between two items stays.
        let blank = items.iter().skip(1).any(|item| self.follows_blank(item));
        (items.len() > 1 && !commented && !blank && self.ends_in_block(last)).then_some(index)
    }
}

/// The items on one line, but for the lines that the item at `block` takes.
fn joined(items: &[Document], block: usize) -> Document {
    let line = items.iter().enumerate().flat_map(|(index, item)| {
        let space = (index > 0).then(Document::space);
        let item = if index == block {
            item.clone()
        } else {
            item.flat()
        };
        space.into_iter().chain([item])
    });
    Document::all(line)
}
