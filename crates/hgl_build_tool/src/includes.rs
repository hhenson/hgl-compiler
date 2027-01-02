//! What `include_str!` and its like are given, read from a crate's sources. The
//! callers find the file and decide what one of the build script's is to them.

use proc_macro2::TokenStream;
use syn::parse::Parser;
use syn::punctuated::Punctuated;
use syn::{Expr, Lit, Token};

/// Where the path of an included file starts.
pub(crate) enum Base {
    /// Beside the source.
    Beside,
    /// In the package's folder.
    Package,
    /// In the folder that the build script writes to.
    Out,
}

/// A file that a macro includes.
pub(crate) struct Included {
    /// The folder that `path` starts in.
    pub(crate) base: Base,
    /// The path from there, without the `/` after the folder of a variable.
    pub(crate) path: String,
}

/// The file that a macro includes which is `given` a text, or a `concat!` of
/// texts that can begin with a folder of Cargo's. None where it cannot be told.
pub(crate) fn included(given: TokenStream) -> Option<Included> {
    let first = arguments(given)?.into_iter().next()?;
    if let Some(path) = text_of(&first) {
        return Some(Included {
            base: Base::Beside,
            path,
        });
    }
    let Expr::Macro(joined) = first else {
        return None;
    };
    if last_name(&joined.mac.path) != "concat" {
        return None;
    }
    let (mut base, mut path) = (Base::Beside, String::new());
    for (at, part) in arguments(joined.mac.tokens)?.iter().enumerate() {
        match part {
            Expr::Macro(read) if at == 0 && last_name(&read.mac.path) == "env" => {
                base = match first_text(read.mac.tokens.clone())?.as_str() {
                    "CARGO_MANIFEST_DIR" => Base::Package,
                    "OUT_DIR" => Base::Out,
                    _ => return None,
                };
            }
            part => path.push_str(&text_of(part)?),
        }
    }
    if !matches!(base, Base::Beside) {
        path = path.trim_start_matches('/').to_owned();
    }
    Some(Included { base, path })
}

fn arguments(given: TokenStream) -> Option<Punctuated<Expr, Token![,]>> {
    Punctuated::<Expr, Token![,]>::parse_terminated
        .parse2(given)
        .ok()
}

/// The text of a string literal.
pub(crate) fn text_of(expression: &Expr) -> Option<String> {
    match expression {
        Expr::Lit(literal) => match &literal.lit {
            Lit::Str(text) => Some(text.value()),
            _ => None,
        },
        Expr::Group(group) => text_of(&group.expr),
        _ => None,
    }
}

/// The string literal that a macro takes first.
pub(crate) fn first_text(given: TokenStream) -> Option<String> {
    text_of(arguments(given)?.first()?)
}

/// A name as Rust compares it: `r#include_str` is `include_str`.
pub(crate) fn plain(name: &syn::Ident) -> String {
    let name = name.to_string();
    name.strip_prefix("r#").unwrap_or(&name).to_owned()
}

/// The own name of a macro or a function, without the path to it.
pub(crate) fn last_name(path: &syn::Path) -> String {
    let last = path.segments.last();
    last.map(|last| plain(&last.ident)).unwrap_or_default()
}
