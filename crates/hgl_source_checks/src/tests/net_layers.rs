//! Each layer of `hgl_net` names only the layers that the table of its `src/lib.rs`
//! allows it.
//!
//! The names of the layers are reserved for this: a path of a layer that has
//! the name of another one in it, `crate::wire::Reader`, `super::wire`,
//! `wire::Reader` or `net::wire`, names that layer, whatever it is renamed to.
//! A variable or a field may be called `frame`; a module of a layer may not.

use proc_macro2::{TokenStream, TokenTree};
use syn::visit::{self, Visit};

/// A layer and the layers that it may name.
const LAYERS: &[(&str, &[&str])] = &[
    ("wire", &[]),
    ("frame", &["wire"]),
    ("link", &["wire"]),
    ("mux", &["wire"]),
    ("codec", &["wire"]),
    ("feed", &["codec"]),
    ("image", &["codec"]),
    ("locator", &["wire"]),
    ("session", &["frame", "link", "mux"]),
];

/// The layers that a file names.
#[derive(Default)]
struct Named(Vec<String>);

impl Named {
    fn name(&mut self, ident: &impl ToString) {
        let ident = ident.to_string();
        let ident = ident.strip_prefix("r#").unwrap_or(&ident);
        if LAYERS.iter().any(|(layer, _)| *layer == ident) && !self.0.iter().any(|n| n == ident) {
            self.0.push(ident.to_owned());
        }
    }

    /// Paths in the arguments of a macro: a name next to `::`, or one of a list
    /// that a `::` opens.
    fn tokens(&mut self, tokens: TokenStream, listed: bool) {
        let tokens: Vec<_> = tokens.into_iter().collect();
        let colon =
            |at: usize| matches!(tokens.get(at), Some(TokenTree::Punct(p)) if p.as_char() == ':');
        for (at, token) in tokens.iter().enumerate() {
            let after = at >= 2 && colon(at - 1) && colon(at - 2);
            match token {
                TokenTree::Ident(i) if listed || after || colon(at + 1) && colon(at + 2) => {
                    self.name(i);
                }
                TokenTree::Group(g) => self.tokens(g.stream(), after),
                _ => {}
            }
        }
    }
}

impl<'a> Visit<'a> for Named {
    fn visit_path(&mut self, path: &'a syn::Path) {
        if path.segments.len() > 1 {
            path.segments.iter().for_each(|s| self.name(&s.ident));
        }
        visit::visit_path(self, path);
    }

    fn visit_use_path(&mut self, path: &'a syn::UsePath) {
        self.name(&path.ident);
        visit::visit_use_path(self, path);
    }

    fn visit_use_name(&mut self, name: &'a syn::UseName) {
        self.name(&name.ident);
    }

    fn visit_use_rename(&mut self, rename: &'a syn::UseRename) {
        self.name(&rename.ident);
    }

    fn visit_item_mod(&mut self, module: &'a syn::ItemMod) {
        self.name(&module.ident);
        visit::visit_item_mod(self, module);
    }

    fn visit_macro(&mut self, call: &'a syn::Macro) {
        self.tokens(call.tokens.clone(), false);
        visit::visit_macro(self, call);
    }
}

/// The layers that `text`, a file of `layer`, names and may not.
fn breaches(layer: &str, allowed: &[&str], text: &str) -> Vec<String> {
    let mut named = Named::default();
    named.visit_file(&syn::parse_file(text).expect("a file of a layer is Rust"));
    named
        .0
        .retain(|n| n != layer && !allowed.contains(&n.as_str()));
    named.0
}

/// The text of each file of a layer: `src/LAYER.rs` and those in `src/LAYER/`.
fn sources(layer: &str) -> Vec<String> {
    let src = crate::workspace("runtime/rust/net/src");
    let mut paths = vec![src.join(layer), src.join(format!("{layer}.rs"))];
    let mut texts = Vec::new();
    while let Some(path) = paths.pop() {
        if path.is_dir() {
            let entries = std::fs::read_dir(path).expect("a directory of a layer");
            paths.extend(entries.map(|e| e.expect("an entry").path()));
        } else if path.extension().is_some() {
            texts.push(std::fs::read_to_string(path).expect("a file of a layer"));
        }
    }
    texts
}

#[test]
fn each_layer_names_only_those_below_it() {
    for (layer, allowed) in LAYERS {
        for text in sources(layer) {
            assert_eq!(breaches(layer, allowed, &text), [""; 0], "named by {layer}");
        }
    }
}

#[test]
fn the_table_has_every_layer() {
    let lib = std::fs::read_to_string(crate::workspace("runtime/rust/net/src/lib.rs"))
        .expect("the source of hgl_net");
    let declared: Vec<_> = lib
        .lines()
        .filter_map(|l| l.strip_prefix("pub mod ")?.strip_suffix(';'))
        .collect();
    let mut listed: Vec<_> = LAYERS.iter().map(|(layer, _)| *layer).collect();
    listed.sort_unstable();
    assert_eq!(declared, listed);
    // The table that people read says the same.
    for (layer, allowed) in LAYERS {
        let row = lib
            .lines()
            .find(|l| l.starts_with(&format!("//! | [`{layer}`] |")))
            .expect("a row");
        let knows = row
            .trim_end_matches(" |")
            .rsplit("| ")
            .next()
            .expect("a cell");
        let expected = match allowed {
            [] => "nothing".to_owned(),
            _ => allowed
                .iter()
                .map(|a| format!("`{a}`"))
                .collect::<Vec<_>>()
                .join(", "),
        };
        assert_eq!(knows, expected, "{layer}");
    }
}

#[test]
fn a_breach_is_found_however_it_is_written() {
    for text in [
        "use crate::link::Link;",
        "use crate::link;",
        "use crate::link as l;",
        "use super::link::Link;",
        "use super::super::link;",
        "use crate::{Error, link::{Link, State}};",
        "use crate as net; fn f() { net::link::go(); }",
        "use super::*; fn f() { link::go(); }",
        "fn f(at: crate :: link :: Link) {}",
        "impl crate::link::Watch for A {}",
        "fn f() { assert!(crate::link::alive()); }",
        "m! { use crate::{Error, link}; }",
        "mod inner { use super::super::r#link::Link; }",
        "mod link;",
    ] {
        assert_eq!(breaches("mux", &["wire"], text), ["link"], "{text}");
    }
}

#[test]
fn what_only_looks_like_a_breach_is_none() {
    for text in [
        "use crate::wire::Reader; use super::{Error, Time, wire as w};",
        "/// See [`crate::link`].\nfn f() { let link = 1; g(link, \"crate::link::A\"); /* crate::link::A */ }",
        "struct A { link: u8 } fn f(a: &A) -> u8 { a.link }",
        "fn f() { let link = 1; assert_eq!(link, 1); A { link: 2 }; }",
        "use super::*; use crate::mux::Turn; mod turns;",
    ] {
        assert_eq!(breaches("mux", &["wire"], text), [""; 0], "{text}");
    }
}
