//! Which files of a crate may write `unsafe`. The engine and `hgl_io` each
//! hold their own sources to it, as a local attribute can override the crate
//! lint. `hgl_io` includes this file alone, by its path. It lies here since an
//! emitted workspace carries this folder with the engine's tests.

use std::path::Path;

/// Panics where a Rust file under `src` writes `unsafe` in its code, as
/// [`line_of_unsafe`] finds it, and is not one of `allowed`. Paths start at the crate directory, in which
/// Cargo and the packed runner both start a test.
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

/// The line, from 1, of the first word `unsafe` in the code of `source`. A
/// comment, a string and a character are no code. What a macro is given is.
pub fn line_of_unsafe(source: &str) -> Option<usize> {
    let in_word = |c: char| c.is_alphanumeric() || c == '_';
    let mut rest = source;
    while let Some(first) = rest.chars().next() {
        let length = if rest.starts_with("//") {
            rest.find('\n').unwrap_or(rest.len())
        } else if rest.starts_with("/*") {
            block_comment(rest)
        } else if first == '"' || (first == '\'' && is_character(rest)) {
            quoted(rest, first)
        } else if in_word(first) {
            let length = rest.find(|c| !in_word(c)).unwrap_or(rest.len());
            match &rest[..length] {
                "unsafe" => {
                    let before = &source[..source.len() - rest.len()];
                    return Some(before.matches('\n').count() + 1);
                }
                "r" | "br" | "cr" => length + raw_string(&rest[length..]),
                _ => length,
            }
        } else {
            first.len_utf8()
        };
        rest = &rest[length..];
    }
    None
}

/// The length of the block comment that `text` starts with. One can hold others.
fn block_comment(text: &str) -> usize {
    let (mut at, mut depth) = (2, 1);
    while depth > 0 {
        let Some(next) = text[at..].find(['/', '*']) else {
            return text.len();
        };
        at += next;
        let step = match text.get(at..at + 2) {
            Some("/*") => {
                depth += 1;
                2
            }
            Some("*/") => {
                depth -= 1;
                2
            }
            _ => 1,
        };
        at += step;
    }
    at
}

/// Whether the `'` that `text` starts with opens a character and no lifetime.
fn is_character(text: &str) -> bool {
    let mut after = text.chars().skip(1);
    after.next() == Some('\\') || after.next() == Some('\'')
}

/// The length of the literal that `text` starts with, up to the `quote` that
/// ends it. A backslash takes the character after it along.
fn quoted(text: &str, quote: char) -> usize {
    let mut escaped = false;
    for (at, c) in text.char_indices().skip(1) {
        if !escaped && c == quote {
            return at + 1;
        }
        escaped = !escaped && c == '\\';
    }
    text.len()
}

/// The length of the raw string whose `#`s and quote `text` starts with, or 0
/// where it has none, as after a name `r`.
fn raw_string(text: &str) -> usize {
    let hashes = text.len() - text.trim_start_matches('#').len();
    if !text[hashes..].starts_with('"') {
        return 0;
    }
    let open = hashes + 1;
    let close = format!("\"{}", "#".repeat(hashes));
    text[open..]
        .find(&close)
        .map_or(text.len(), |end| open + end + close.len())
}
