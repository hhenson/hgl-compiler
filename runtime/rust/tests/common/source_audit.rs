//! Which files of a crate may write `unsafe`. The engine and `hgl_io` each
//! hold their own sources to it, as a local attribute can override the crate
//! lint. `hgl_io` includes this file alone, by its path. It lies here since an
//! emitted workspace carries this folder with the engine's tests. That workspace
//! has no crate of anyone else, so the few tokens that matter are read by hand.

use std::path::Path;

/// Panics where a Rust file under `src` writes `unsafe` and is not one of
/// `allowed`. Paths start at the crate directory, in which Cargo and the packed
/// runner both start a test.
pub fn unsafe_stays_in(allowed: &[&str]) {
    // Miri's isolation does not allow this source audit to read the filesystem.
    if cfg!(miri) {
        return;
    }

    for file in allowed {
        assert!(Path::new(file).is_file(), "missing source {file}");
    }
    let mut directories = vec![Path::new("src").to_path_buf()];
    while let Some(directory) = directories.pop() {
        for entry in directory.read_dir().unwrap() {
            let entry = entry.unwrap();
            let path = entry.path();
            if allowed.iter().any(|file| path == Path::new(file)) {
                continue;
            }
            if entry.file_type().unwrap().is_dir() {
                directories.push(path);
            } else if path.extension().is_some_and(|extension| extension == "rs") {
                let source = std::fs::read_to_string(&path).unwrap();
                if let Some(line) = line_of_unsafe(&source) {
                    panic!("{}:{line} writes unsafe", path.display());
                }
            }
        }
    }
}

/// The line, from 1, of the first keyword `unsafe` in the text of a Rust file. A
/// comment, a literal (with any suffix), a lifetime and an identifier such as
/// `r#unsafe` hold none. What a macro is given is read too.
pub fn line_of_unsafe(source: &str) -> Option<usize> {
    let mut rest = after_first_line_for_the_shell(source);
    while let Some(first) = rest.chars().next() {
        let length = if let Some(length) = comment(rest) {
            length
        } else if first == '"' {
            string(rest)
        } else if first == '\'' {
            character_or_lifetime(rest)
        } else if in_word(first) {
            let length = word(rest);
            if &rest[..length] == "unsafe" {
                let before = &source[..source.len() - rest.len()];
                return Some(before.matches('\n').count() + 1);
            }
            raw(rest, length).unwrap_or(length)
        } else {
            first.len_utf8()
        };
        rest = &rest[length..];
    }
    None
}

/// Rust leaves out a byte order mark, and a first line that begins with `#!` and is no
/// attribute.
fn after_first_line_for_the_shell(source: &str) -> &str {
    let source = source.strip_prefix('\u{feff}').unwrap_or(source);
    let Some(mut next) = source.strip_prefix("#!") else {
        return source;
    };
    loop {
        next = next.trim_start_matches(is_space);
        match comment(next) {
            Some(length) => next = &next[length..],
            None if next.starts_with('[') => return source,
            None => return &source[source.find('\n').unwrap_or(source.len())..],
        }
    }
}

/// The white space of Rust's grammar.
fn is_space(c: char) -> bool {
    matches!(
        c,
        '\t'..='\r' | ' ' | '\u{85}' | '\u{200e}' | '\u{200f}' | '\u{2028}' | '\u{2029}'
    )
}

/// Whether `c` is part of an identifier, a keyword or a number. Outside ASCII, a file that
/// compiles has nothing else there but white space.
fn in_word(c: char) -> bool {
    c == '_' || c.is_ascii_alphanumeric() || !(c.is_ascii() || is_space(c))
}

/// Whether `c` can begin a lifetime name or a literal suffix.
fn starts_ident(c: char) -> bool {
    in_word(c) && !c.is_ascii_digit()
}

/// The length of a literal suffix at the start of `text`, if one is there.
fn suffix(text: &str) -> usize {
    match text.chars().next() {
        Some(first) if starts_ident(first) => word(text),
        _ => 0,
    }
}

/// The length of the word at the start of `text`.
fn word(text: &str) -> usize {
    text.find(|c| !in_word(c)).unwrap_or(text.len())
}

/// The length of the comment at the start of `text`, if one is there. Block comments nest.
fn comment(text: &str) -> Option<usize> {
    if text.starts_with("//") {
        return Some(text.find('\n').unwrap_or(text.len()));
    }
    if !text.starts_with("/*") {
        return None;
    }
    let (mut depth, mut at) = (1, 2);
    while depth > 0 {
        let pair = text.as_bytes().get(at..at + 2)?;
        let (deeper, step) = match pair {
            b"/*" => (1, 2),
            b"*/" => (-1, 2),
            _ => (0, 1),
        };
        depth += deeper;
        at += step;
    }
    Some(at)
}

/// The length of the string at the start of `text`, where a backslash escapes a quote,
/// together with any literal suffix.
fn string(text: &str) -> usize {
    let mut at = 1;
    loop {
        match text.as_bytes().get(at).expect("a string is closed") {
            b'"' => {
                let end = at + 1;
                return end + suffix(&text[end..]);
            }
            b'\\' => at += 2,
            _ => at += 1,
        }
    }
}

/// The length of the character literal (with any suffix) or lifetime at the start of
/// `text`, or of the quote alone where neither follows.
fn character_or_lifetime(text: &str) -> usize {
    if text.starts_with(r"'\") {
        // The escaped character can be a quote itself.
        let end = 4 + text[3..].find('\'').expect("a character is closed");
        return end + suffix(&text[end..]);
    }
    let after = &text[1..];
    let mut next = after.chars();
    let Some(first) = next.next() else {
        return 1;
    };
    if next.next() == Some('\'') {
        let end = 1 + first.len_utf8() + 1;
        return end + suffix(&text[end..]);
    }
    // Raw lifetimes (`'r#unsafe`) and ordinary lifetimes (`'unsafe`).
    if let Some(raw_ident) = after.strip_prefix("r#")
        && raw_ident.chars().next().is_some_and(starts_ident)
    {
        return 3 + word(raw_ident);
    }
    if starts_ident(first) {
        return 1 + word(after);
    }
    1
}

/// The length of the raw string (with any suffix) or raw identifier at the start of
/// `text`, if its first word, which has this length, begins one.
fn raw(text: &str, length: usize) -> Option<usize> {
    let prefix = &text[..length];
    if !matches!(prefix, "r" | "br" | "cr") {
        return None;
    }
    let after = &text[length..];
    let quoted = after.trim_start_matches('#');
    let hashes = &after[..after.len() - quoted.len()];
    if let Some(inner) = quoted.strip_prefix('"') {
        let end = format!("\"{hashes}");
        let inner = inner.find(&end).expect("a raw string is closed");
        let end = length + hashes.len() + 1 + inner + end.len();
        return Some(end + suffix(&text[end..]));
    }
    (prefix == "r" && hashes == "#").then(|| length + 1 + word(quoted))
}
