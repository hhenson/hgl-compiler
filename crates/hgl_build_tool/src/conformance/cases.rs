//! Join comments to parser declarations and TST-12/TST-18 rejection owners.

use std::collections::BTreeMap;

use hgl_parser::ast::{AstNode, ModuleDecl, TestDecl};
use hgl_parser::{HasSpan, SyntaxKind as K, SyntaxNode};
use hgl_runner::RejectionSource;
use hgl_source::Span;

use super::{ACCEPTED, REALTIME, REJECTED, RUNTIME};
use crate::Result;

#[derive(Debug)]
pub(super) struct Case {
    pub name: String,
    pub suite: String,
    pub rules: Vec<String>,
    pub agreed: bool,
    pub value_only: bool,
}

type Metadata = (Vec<String>, bool);

fn metadata(text: &str) -> Result<Option<Metadata>> {
    if text.is_empty() {
        return Ok(None);
    }
    let lines: Vec<_> = text
        .split(['\r', '\n'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    let rules = lines.iter().position(|s| *s == "Rules:");
    let status = lines.iter().position(|s| *s == "Status:");
    let (first, last) = match (rules, status) {
        (None, None) => return Ok(None),
        (Some(a), Some(b)) if a + 1 < b && b + 2 == lines.len() => (a + 1, b),
        _ => return Err("expected Rules: followed by Status: and a single status".into()),
    };
    let ids = lines[first..last]
        .iter()
        .flat_map(|l| l.split(','))
        .map(|id| id.trim().to_owned())
        .collect();
    let agreed = match lines[last + 1].split(';').next().unwrap().trim() {
        "agreed" => true,
        "proposed" => false,
        _ => return Err("Status: must be agreed or proposed".into()),
    };
    Ok(Some((ids, agreed)))
}

#[derive(Default)]
struct Comments {
    // A key records that some comment carried metadata. Its value is
    // absent when the last attached doc comment had none of its own.
    docs: BTreeMap<u32, Option<Metadata>>,
    calls: Vec<(u32, K)>,
}

impl Comments {
    fn read(root: &SyntaxNode) -> Result<Self> {
        let mut result = Self::default();
        // A contiguous group of # lines is one record. Only a group with
        // metadata can supersede a doc comment. A new doc always supersedes it.
        let mut attached = Ok(None);
        let mut has_record = false;
        let mut block = false;
        let mut lines = String::new();
        let mut breaks = 0;
        for token in root
            .descendants_with_tokens()
            .filter_map(|e| e.into_token())
        {
            let at = token.span().start;
            let annotation =
                token.kind() == K::LineComment && token.text().starts_with("# expect-error(");
            if token.kind() == K::LineComment && !annotation {
                lines.push_str(&token.text()[1..]);
                lines.push('\n');
                breaks = 0;
                continue;
            }
            if token.kind() == K::Newline {
                breaks += 1;
                if breaks < 2 {
                    continue;
                }
            }
            if token.kind() == K::Whitespace {
                continue;
            }
            let group = metadata(&lines);
            if !matches!(group, Ok(None)) {
                has_record = true;
                attached = group;
                block = false;
            }
            lines.clear();
            breaks = 0;
            match token.kind() {
                K::DocComment => {
                    let text = token
                        .text()
                        .trim_start_matches("/**")
                        .trim_end_matches("*/");
                    attached = metadata(text);
                    has_record |= !matches!(attached, Ok(None));
                    block = true;
                }
                K::LineComment if annotation && block => {
                    return Err("expect-error between documentation and declaration".into());
                }
                k if k.is_trivia() => {}
                k => {
                    if has_record {
                        result.docs.insert(at, attached?);
                        has_record = false;
                    }
                    attached = Ok(None);
                    block = false;
                    if matches!(k, K::KwRun | K::KwEval) {
                        result.calls.push((at, k));
                    }
                }
            }
        }
        if has_record || metadata(&lines)?.is_some() {
            return Err("unattached Rules:/Status:".into());
        }
        Ok(result)
    }
}

// UNIT-1: use the parser's path segments, including across continuations.
pub(super) fn module(root: &SyntaxNode, header_error: impl Fn(u32) -> bool) -> Result<String> {
    let decl = root
        .first_child()
        .and_then(ModuleDecl::cast)
        .ok_or("missing module")?;
    if decl.part().is_none()
        && decl
            .syntax()
            .descendants_with_tokens()
            .any(|e| e.kind() == K::KwPart)
    {
        return Err("missing module part name".into());
    }
    let path = decl
        .path()
        .filter(|p| p.is_complete())
        .ok_or("invalid module path")?;
    // LEX-2, LEX-5: header trivia extends up to the next item or EOF.
    // An unclosed comment can consume every remaining line of the file.
    let end = decl.syntax().span().end;
    let mut boundary = root.span().end;
    let mut same_line = true;
    for token in root
        .descendants_with_tokens()
        .filter_map(|e| e.into_token())
        .skip_while(|t| t.span().start < end)
    {
        if token.kind() == K::Newline {
            same_line = false;
        }
        if same_line && token.kind() == K::Unknown {
            return Err("malformed module declaration".into());
        }
        if !token.kind().is_trivia() {
            boundary = token.span().start;
            break;
        }
    }
    if header_error(boundary) {
        return Err("malformed module declaration".into());
    }
    Ok(path.dotted())
}

struct Declaration {
    span: Span,
    name: String,
    rejected: bool,
    integration: bool,
}

fn declarations(
    root: &SyntaxNode,
    source: &hgl_source::SourceFile,
    owners: &[RejectionSource],
) -> Vec<Declaration> {
    let mut result = Vec::new();
    for owner in owners {
        let name = owner.name.clone().unwrap_or_else(|| {
            let word = owner.label.split_whitespace().next().unwrap();
            format!("{word}@{}", source.line_number(owner.span.start))
        });
        result.push(Declaration {
            span: owner.span,
            name,
            rejected: true,
            integration: owner.integration,
        });
    }
    for test in root.descendants().filter_map(TestDecl::cast) {
        let Some(name) = test.name() else { continue };
        let mut span = test.syntax().span();
        if owners.iter().any(|o| contains(o.span, name.span().start)) {
            continue;
        }
        // SDOC-1: the syntax node may start with its documentation.
        if let Some(first) = test
            .syntax()
            .descendants_with_tokens()
            .filter_map(|e| e.into_token())
            .find(|t| !t.kind().is_trivia())
        {
            span.start = first.span().start;
        }
        result.push(Declaration {
            span,
            name: name.text().into(),
            rejected: false,
            integration: test.is_integration(),
        });
    }
    result
}

fn contains(span: Span, offset: u32) -> bool {
    (span.start..span.end).contains(&offset)
}

pub(super) fn read(
    root: &SyntaxNode,
    source: &hgl_source::SourceFile,
    module: &str,
    suite: &str,
    program: bool,
    owners: &[RejectionSource],
) -> Result<Vec<Case>> {
    let mut comments = Comments::read(root)?;
    if !owners.is_empty() && suite != REJECTED {
        return Err(format!("expect-error in {suite}").into());
    }
    for &(at, kind) in &comments.calls {
        if suite == ACCEPTED
            || (suite == REJECTED && !owners.iter().any(|o| contains(o.span, at)))
            || (suite == RUNTIME && kind == K::KwRun)
        {
            return Err(format!(
                "line {}: misplaced eval/run in {suite}",
                source.line_number(at)
            )
            .into());
        }
    }
    let mut cases = Vec::new();
    for decl in declarations(root, source, owners) {
        let name = format!("{module}::{}", decl.name);
        let (rules, agreed) = comments
            .docs
            .remove(&decl.span.start)
            .flatten()
            .ok_or_else(|| format!("{name}: missing Rules:/Status:"))?;
        let suite = if suite == REJECTED && !decl.rejected {
            if !program {
                return Err(format!("{name}: missing expect-error").into());
            }
            ACCEPTED
        } else {
            suite
        };
        let has = |kind| {
            comments
                .calls
                .iter()
                .any(|&(at, k)| k == kind && contains(decl.span, at))
        };
        // TST-17: only the real-time tier selects integration tests.
        if decl.integration != (suite == REALTIME) || (decl.integration && !has(K::KwRun)) {
            return Err(format!("{name}: wrong integration tier or missing run").into());
        }
        cases.push(Case {
            name,
            suite: suite.into(),
            rules,
            agreed,
            value_only: suite == RUNTIME && !has(K::KwEval),
        });
    }
    if let Some((&at, _)) = comments.docs.first_key_value() {
        return Err(format!(
            "line {}: Rules:/Status: attached to a non-case",
            source.line_number(at)
        )
        .into());
    }
    Ok(cases)
}
