//! Every piece of HGL in the pinned specification lexes cleanly.
//!
//! The corpus is each fenced `hgl` block in the Markdown under `spec/` and
//! each `.hgl` file there. For every item the test checks that
//!
//! * the tokens cover the text exactly, in order, with no gap or overlap;
//! * no token is `Unknown`;
//! * lexing and literal validation report nothing.
//!
//! A second test rewrites every item with Windows (CRLF) and classic Mac
//! (CR) line breaks and checks that nothing but the line-break text changes.
//!
//! This is a smoke test of the lexer against real HGL, not conformance: it
//! says nothing about whether the token *kinds* are the right ones. It does
//! catch a symbol or literal form the specification uses that the lexer does
//! not know.

use std::fs;
use std::path::{Path, PathBuf};

use hgl_diagnostics::{Diagnostics, render};
use hgl_lexer::{Token, TokenKind, lex, literal};
use hgl_source::{LineCol, SourceMap};

/// One piece of HGL source and where it came from.
struct Sample {
    /// For example `spec/hgl_spec/spec/language/source-text.md:12`.
    origin: String,
    text: String,
}

/// The `spec/` directory at the workspace root.
fn spec_root() -> PathBuf {
    // CARGO_MANIFEST_DIR is this crate's directory, set by Cargo when it
    // compiles the test. The workspace root is two levels up.
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../spec")
}

/// Collects every file under `directory`, depth first, in name order so the
/// test visits files in the same order on every machine.
fn files_under(directory: &Path, found: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(directory) else {
        return;
    };
    let mut paths: Vec<PathBuf> = entries.flatten().map(|entry| entry.path()).collect();
    paths.sort();
    for path in paths {
        if path.is_dir() {
            // `hgl_core` has its own nested `spec/hgl_spec` submodule; test only top-level `spec/`.
            if !path.ends_with(Path::new("hgl_core").join("spec").join("hgl_spec")) {
                files_under(&path, found);
            }
        } else {
            found.push(path);
        }
    }
}

/// The fenced `hgl` blocks of a Markdown document, each with the 1-based
/// line number of its first line of code.
fn hgl_blocks(markdown: &str) -> Vec<(usize, String)> {
    let mut blocks = Vec::new();
    // `Some((first_line, text_so_far))` while inside a block.
    let mut open: Option<(usize, String)> = None;
    for (index, line) in markdown.lines().enumerate() {
        let fence = line.trim_start().starts_with("```");
        match (&mut open, fence) {
            (None, true) if line.trim() == "```hgl" => open = Some((index + 2, String::new())),
            (Some(_), true) => blocks.extend(open.take()),
            (Some((_, text)), false) => {
                text.push_str(line);
                text.push('\n');
            }
            _ => {}
        }
    }
    blocks
}

/// Every sample in the pinned specification.
fn corpus() -> Vec<Sample> {
    let root = spec_root();
    let mut files = Vec::new();
    files_under(&root, &mut files);

    let mut samples = Vec::new();
    for path in files {
        let origin = path
            .strip_prefix(&root)
            .unwrap_or(&path)
            .display()
            .to_string();
        let extension = path.extension().and_then(|extension| extension.to_str());
        match extension {
            Some("hgl") => {
                let text = fs::read_to_string(&path).expect("readable HGL file");
                samples.push(Sample { origin, text });
            }
            Some("md") => {
                let markdown = fs::read_to_string(&path).expect("readable Markdown file");
                for (line, text) in hgl_blocks(&markdown) {
                    samples.push(Sample {
                        origin: format!("{origin}:{line}"),
                        text,
                    });
                }
            }
            _ => {}
        }
    }
    samples
}

/// Splits `text` into lines at LF, CRLF, or lone CR (LEX-15).
fn split_lines(text: &str) -> Vec<&str> {
    let mut lines = Vec::new();
    let bytes = text.as_bytes();
    let mut start = 0;
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\r' {
            lines.push(&text[start..i]);
            if bytes.get(i + 1) == Some(&b'\n') {
                i += 2;
            } else {
                i += 1;
            }
            start = i;
        } else if bytes[i] == b'\n' {
            lines.push(&text[start..i]);
            i += 1;
            start = i;
        } else {
            i += 1;
        }
    }
    if start < text.len() || lines.is_empty() {
        lines.push(&text[start..]);
    }
    lines
}

/// The 0-based line an annotation before `next` applies to (TST-12).
fn annotated_line(lines: &[&str], next: usize) -> usize {
    let Some(first) = lines.get(next) else {
        return next;
    };
    let first = first.trim_start_matches([' ', '\t']);
    if !first.starts_with("/**") || first.starts_with("/**/") {
        return next;
    }
    let mut line = next;
    let mut rest = &first[3..];
    loop {
        if let Some(end) = rest.find("*/") {
            rest = &rest[end + 2..];
            break;
        }
        line += 1;
        let Some(text) = lines.get(line) else {
            return next;
        };
        rest = text;
    }
    loop {
        let code = rest.trim();
        if !code.is_empty() {
            let declaration = !code.starts_with('#') && !code.starts_with("/*");
            return if declaration { line } else { next };
        }
        line += 1;
        let Some(text) = lines.get(line) else {
            return next;
        };
        rest = text;
    }
}

/// 1-based `(line, code)` pairs from `# expect-error(parse, "<code>")` annotations.
fn expected_parse_errors(text: &str) -> Vec<(usize, String)> {
    let lines = split_lines(text);
    let mut expected = Vec::new();
    for (index, line) in lines.iter().enumerate() {
        let Some(inside) = line
            .trim()
            .strip_prefix("# expect-error(")
            .and_then(|rest| rest.strip_suffix(')'))
        else {
            continue;
        };
        let Some((category, code)) = inside.split_once(',') else {
            continue;
        };
        if category.trim() != "parse" {
            continue;
        }
        let mut next = index + 1;
        while lines
            .get(next)
            .is_some_and(|line| line.trim().starts_with("# expect-error("))
        {
            next += 1;
        }
        expected.push((
            annotated_line(&lines, next) + 1,
            code.trim().trim_matches('"').to_string(),
        ));
    }
    expected
}

/// The line, from 1, that a parse error at `line` and `column` of `text`
/// is matched at (TST-13): inside a text block or a comment, the end of the
/// file included where it is left unclosed, the line it begins on. Inside
/// the documentation comment of a declaration that TST-12 sends an
/// annotation past, it is the line the declaration begins on.
fn matched_line(text: &str, line: usize, column: usize) -> usize {
    let mut sources = SourceMap::new();
    let file = sources.add("<sample>", text).expect("a source file");
    let source = sources.file(file);
    let at = (line, column);
    let place = |offset: u32| {
        let place = source.line_col(offset);
        (place.line as usize, place.column as usize)
    };
    for token in lex(&sources, file, &mut Diagnostics::new()) {
        let written = source.slice(token.span);
        let closed = match token.kind {
            TokenKind::Str if written.starts_with("\"\"\"") => is_closed_text_block(written),
            TokenKind::BlockComment | TokenKind::DocComment => {
                written.len() >= 4 && written.ends_with("*/")
            }
            _ => continue,
        };
        let (start, end) = (place(token.span.start), place(token.span.end));
        if start <= at && (at < end || (at == end && !closed)) {
            if token.kind != TokenKind::DocComment {
                return start.0;
            }
            return annotated_line(&split_lines(text), start.0 - 1) + 1;
        }
    }
    line
}

/// Whether `text`, which begins with `"""`, is a text block that is closed
/// (LEX-25): a last `"""` whose first quote a backslash escapes is no end.
fn is_closed_text_block(text: &str) -> bool {
    let Some(body) = text
        .strip_prefix("\"\"\"")
        .and_then(|rest| rest.strip_suffix("\"\"\""))
    else {
        return false;
    };
    let backslashes = body.bytes().rev().take_while(|&byte| byte == b'\\');
    backslashes.count().is_multiple_of(2)
}

/// TST-13, TST-12, LEX-25: an error at the end of the file is matched where
/// the token it leaves unclosed begins, and one in a declaration's
/// documentation comment at the declaration.
#[test]
fn an_error_in_an_unclosed_token_is_matched_where_the_token_begins() {
    let end = |text: &str| {
        let last = text.rsplit('\n').next().expect("a last line");
        matched_line(text, text.matches('\n').count() + 1, last.len() + 1)
    };
    assert_eq!(end("module m\n/** left open\nto the end"), 2);
    assert_eq!(end("module m\n/* left open\nto the end"), 2);
    let block = "module m\nconst A: str = \"\"\"\n    text\n    ";
    assert_eq!(end(&format!("{block}\\\"\"\"")), 2, "an escaped quote");
    assert_eq!(
        end(&format!("{block}\\\\\"\"\"")),
        4,
        "an escaped backslash"
    );
    let documented = "module m\n/** Says\nwhat it is. */\nconst A: i64 = 1\n";
    assert_eq!(matched_line(documented, 3, 1), 4, "the declaration's line");
    assert_eq!(matched_line(documented, 4, 1), 4);
}

#[test]
fn the_specification_corpus_lexes_cleanly() {
    let samples = corpus();
    // An empty corpus means the submodules are not checked out. Passing
    // then would report success for a check that never ran.
    assert!(
        !samples.is_empty(),
        "no HGL found under spec/; run `git submodule update --init`"
    );

    // Shown by `cargo test -- --nocapture`.
    println!(
        "lexing {} samples from the pinned specification",
        samples.len()
    );

    let mut failures = Vec::new();
    for sample in &samples {
        let mut sources = SourceMap::new();
        let file = sources
            .add(sample.origin.clone(), sample.text.clone())
            .unwrap();
        let mut diagnostics = Diagnostics::new();
        let tokens = lex(&sources, file, &mut diagnostics);
        literal::validate_literals(&sources, file, &tokens, &mut diagnostics);

        // Lossless: each token starts where the last one ended, and the last
        // one ends at the end of the text.
        let mut position = 0;
        for token in &tokens {
            assert_eq!(
                token.span.start, position,
                "gap or overlap in {}",
                sample.origin
            );
            assert!(!token.span.is_empty(), "empty token in {}", sample.origin);
            position = token.span.end;
        }
        assert_eq!(
            position as usize,
            sources.file(file).text().len(),
            "text left over in {}",
            sample.origin
        );

        let origin = sample.origin.replace('\\', "/");
        if origin.starts_with("hgl_core/tests/conformance/language/rejected/") {
            let mut remaining = expected_parse_errors(&sample.text);
            let mut unexpected_char_lines = Vec::new();
            let source = sources.file(file);
            for diagnostic in diagnostics.as_slice() {
                let place = source.line_col(diagnostic.primary.span.start);
                let line = matched_line(&sample.text, place.line as usize, place.column as usize);
                let code = diagnostic.code.as_str();
                if diagnostic.category != hgl_diagnostics::Category::Parse {
                    failures.push(render::to_string(&sources, &diagnostics));
                    break;
                }
                if let Some(pos) = remaining.iter().position(|(l, c)| *l == line && c == code) {
                    remaining.remove(pos);
                    if code == "syntax.unexpected_character" {
                        unexpected_char_lines.push(line);
                    }
                } else {
                    failures.push(render::to_string(&sources, &diagnostics));
                    break;
                }
            }
            for token in tokens
                .iter()
                .filter(|token| token.kind == TokenKind::Unknown)
            {
                let line = source.line_col(token.span.start).line as usize;
                if let Some(pos) = unexpected_char_lines.iter().position(|l| *l == line) {
                    unexpected_char_lines.remove(pos);
                } else {
                    failures.push(format!(
                        "{origin}:{line}: unexpected Unknown token without `syntax.unexpected_character`"
                    ));
                }
            }
            continue;
        }

        let unknown = tokens.iter().any(|token| token.kind == TokenKind::Unknown);
        if unknown || !diagnostics.is_empty() {
            failures.push(render::to_string(&sources, &diagnostics));
        }
    }
    assert!(
        failures.is_empty(),
        "{} of {} samples did not lex cleanly:\n{}",
        failures.len(),
        samples.len(),
        failures.join("\n")
    );
}

/// What the line-break test compares for one token: its kind, where it
/// starts, and its text with every line break written as LF.
type Observation = (TokenKind, LineCol, String);

/// Lexes `text` and returns one [`Observation`] per token, with the number
/// of diagnostics reported.
fn observe(origin: &str, text: &str) -> (Vec<Observation>, usize) {
    let mut sources = SourceMap::new();
    let file = sources.add(origin, text).unwrap();
    let mut diagnostics = Diagnostics::new();
    let tokens: Vec<Token> = lex(&sources, file, &mut diagnostics);
    literal::validate_literals(&sources, file, &tokens, &mut diagnostics);
    let source = sources.file(file);
    let observations = tokens
        .iter()
        .map(|token| {
            // CRLF first, so its carriage return is not rewritten twice.
            let text = source
                .slice(token.span)
                .replace("\r\n", "\n")
                .replace('\r', "\n");
            (token.kind, source.line_col(token.span.start), text)
        })
        .collect();
    (observations, diagnostics.len())
}

#[test]
fn the_corpus_lexes_alike_under_every_line_break_form() {
    // LEX-15.
    // LF, CRLF and CR are each one line break and mean the same.
    let samples = corpus();
    assert!(
        !samples.is_empty(),
        "no HGL found under spec/; run `git submodule update --init`"
    );
    for sample in &samples {
        // Start from LF whatever the checkout wrote: Git on Windows may
        // have given the `.hgl` files CRLF.
        let with_lf = sample.text.replace("\r\n", "\n").replace('\r', "\n");
        let (expected, expected_diagnostics) = observe(&sample.origin, &with_lf);
        for (name, line_break) in [("CRLF", "\r\n"), ("CR", "\r")] {
            let rewritten = with_lf.replace('\n', line_break);
            let (observed, diagnostics) = observe(&sample.origin, &rewritten);
            assert_eq!(
                diagnostics, expected_diagnostics,
                "{} with {name} line breaks",
                sample.origin
            );
            // Same kinds, same line and column, same text once line breaks
            // are written alike. `{:#?}` is not used: the lists are long.
            assert_eq!(
                observed.len(),
                expected.len(),
                "{} with {name}",
                sample.origin
            );
            for (observed, expected) in observed.iter().zip(&expected) {
                assert_eq!(
                    observed, expected,
                    "{} with {name} line breaks",
                    sample.origin
                );
            }
        }
    }
}

#[test]
fn block_extraction_finds_only_hgl_fences() {
    let markdown = "\
intro
```hgl
let a = 1
```
```ebnf
a = b ;
```
- item
  ```hgl
  let b = 2
  ```
";
    let blocks = hgl_blocks(markdown);
    assert_eq!(
        blocks,
        [
            (3, "let a = 1\n".to_string()),
            (10, "  let b = 2\n".to_string())
        ]
    );
}
