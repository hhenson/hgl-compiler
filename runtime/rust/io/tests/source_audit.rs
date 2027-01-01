//! Which files of the engine and of `hgl_io` may write `unsafe`. Their sources are held to it
//! here as well as by the crate lint, which a local attribute can override. Both are read from
//! this crate: the engine is carried into each generated workspace, where it has no crate of
//! anyone else, and the audit needs `proc_macro2` to lex Rust.

use std::path::Path;

use proc_macro2::{Delimiter, TokenStream, TokenTree};

/// The line, from 1, of the first keyword `unsafe` in `source`. A comment, a literal and an
/// identifier such as `r#unsafe` are none. What a macro is given is read too.
fn line_of_unsafe(source: &str) -> Option<usize> {
    fn first(tokens: TokenStream) -> Option<usize> {
        tokens.into_iter().find_map(|token| match token {
            TokenTree::Ident(word) if word == "unsafe" => Some(word.span().start().line),
            TokenTree::Group(group) => first(group.stream()),
            _ => None,
        })
    }
    first(tokens(source))
}

/// The tokens of a file. Rust leaves out a byte order mark, and a first line that begins with
/// `#!` and is no attribute; the line end stays, so that the lines keep their numbers.
fn tokens(source: &str) -> TokenStream {
    let source = source.strip_prefix('\u{feff}').unwrap_or(source);
    let whole = source.parse::<TokenStream>();
    let attribute = |tokens: &TokenStream| {
        let third = tokens.clone().into_iter().nth(2);
        matches!(third, Some(TokenTree::Group(group)) if group.delimiter() == Delimiter::Bracket)
    };
    if source.starts_with("#!") && !whole.as_ref().is_ok_and(attribute) {
        let end = source.find('\n').unwrap_or(source.len());
        return source[end..].parse().expect("a source file is Rust");
    }
    whole.expect("a source file is Rust")
}

/// Panics where a Rust file under `root` writes `unsafe` and is not one of `allowed`, whose
/// paths start at `root`. Cargo and the packed runner both start a test in its crate's folder.
fn unsafe_stays_in(root: &str, allowed: &[&str]) {
    let root = Path::new(root);
    let allowed: Vec<_> = allowed.iter().map(|file| root.join(file)).collect();
    for file in &allowed {
        assert!(file.is_file(), "missing source {}", file.display());
    }
    let mut directories = vec![root.to_path_buf()];
    while let Some(directory) = directories.pop() {
        for entry in directory.read_dir().unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                directories.push(path);
            } else if path.extension().is_some_and(|extension| extension == "rs")
                && !allowed.contains(&path)
            {
                let source = std::fs::read_to_string(&path).unwrap();
                if let Some(line) = line_of_unsafe(&source) {
                    panic!("{}:{line} writes unsafe", path.display());
                }
            }
        }
    }
}

#[test]
#[cfg_attr(miri, ignore = "its isolation does not allow reading the sources")]
fn unsafe_stays_in_kernel() {
    unsafe_stays_in("src", &["kernel.rs"]);
}

#[test]
#[cfg_attr(miri, ignore = "its isolation does not allow reading the sources")]
fn unsafe_stays_in_the_engines_memory_and_stored() {
    unsafe_stays_in(
        "../src",
        &[
            "memory.rs",
            "memory/link.rs",
            "memory/records.rs",
            "memory/slab.rs",
            "memory/tests.rs",
            "stored.rs",
        ],
    );
}

/// hgl-compiler#5687: the word in a comment, a literal or another identifier is not the keyword.
#[test]
fn a_source_without_the_keyword_passes() {
    for source in [
        "mod readiness; // no unsafe here",
        "/* one /* unsafe */ unsafe */ mod turns;",
        "/// Writes no unsafe code.\nmod turns;",
        r#"const SAID: &str = "an \" unsafe // word";"#,
        r##"const SAID: &[u8] = br#"an " unsafe word"#;"##,
        "#![deny(unsafe_code)]",
        "fn r#unsafe() {}",
        "fn unsafe\u{301}() {}",
        "#!/usr/bin/env unsafe\nmod turns;",
    ] {
        assert_eq!(line_of_unsafe(source), None, "{source}");
    }
}

/// hgl-compiler#5687: nothing before the keyword hides it, a first line for the shell included.
#[test]
fn the_keyword_is_found_at_its_line() {
    for source in [
        "// safe\nunsafe fn read() {}",
        "const LINK: &str = \"http://a\";\nunsafe fn read() {}",
        "/* safe\n*/ unsafe fn read() {}",
        "const QUOTE: char = '\"';\nunsafe fn read() {} // \"",
        "fn of<'a>(r: &'a str) {\nunsafe { read(r) } }",
        "#!/bin/echo \"\nfn f() { unsafe { core::ptr::read_volatile(&0); } }",
        "#![allow(unsafe_code)]\nfn f() { call!(unsafe { read() }); }",
        "\u{feff}#!/bin/echo '\nunsafe fn read() {}",
    ] {
        assert_eq!(line_of_unsafe(source), Some(2), "{source}");
    }
}
