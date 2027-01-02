//! The guard's first step: read the analyser's Rust files into modules, units and
//! definitions (hgl-compiler#1957, stage 0 of #1951).
//!
//! Every `.rs` file under `src` is parsed with `syn`. The module tree is then
//! followed from `lib.rs` through `mod` declarations, so a file no declaration
//! reaches has no unit. Code under `#[cfg(test)]` is left out: the guard holds the
//! analyser's own code, not its tests. A *unit* is a file, or a family root with its
//! private children (a family is named in the table).
//!
//! This module only collects. Name resolution is in `resolve.rs`, and `walk.rs`
//! reads the function bodies.

use std::collections::{BTreeMap, HashMap, HashSet};

use syn::punctuated::Punctuated;
use syn::{Attribute, Block, Expr, Item, Signature, Token, Type};

/// The index of a module in [`Crate::modules`].
pub(crate) type ModId = usize;
/// The index of a definition in [`Crate::defs`].
pub(crate) type DefId = usize;

/// The crate that holds layers 1 to 4 (#3748), read as a module of this name. Cargo
/// keeps it from calling up, so the table has it as one unit. The guard still reads it,
/// for the types of its fields and results: without them the calls of the layers above
/// are not resolved.
pub(crate) const LOWER: &str = "hgl_program";

/// What a definition is. Only the distinctions the guard acts on are kept.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Fn,
    Method,
    Struct,
    Enum,
    Const,
    Alias,
    Trait,
    Macro,
}

impl Kind {
    /// A struct, enum or trait: something a value can have as its type.
    pub(crate) fn is_type(self) -> bool {
        matches!(self, Kind::Struct | Kind::Enum | Kind::Trait)
    }
}

/// What the guard knows of a value's type: a definition of this crate, a standard
/// wrapper around other types, a type from another crate, or nothing.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Ty {
    Def(DefId),
    Wrap(String, Vec<Ty>),
    Extern,
    Unknown,
}

/// The names a module or a block brings into scope with `use`.
#[derive(Clone, Default)]
pub(crate) struct Scope {
    pub(crate) imports: HashMap<String, Vec<String>>,
    pub(crate) globs: Vec<Vec<String>>,
}

/// One Rust module: a file, or an inline `mod x { }`.
pub(crate) struct Module {
    pub(crate) path: Vec<String>,
    /// The file that holds it; an inline module shares its parent's file.
    pub(crate) file: String,
    /// How many segments of `path` name the file's own module.
    pub(crate) file_depth: usize,
    /// The index of its unit in [`Crate::units`].
    pub(crate) unit: usize,
    pub(crate) parent: Option<ModId>,
    pub(crate) items: HashMap<String, DefId>,
    pub(crate) macros: HashMap<String, DefId>,
    pub(crate) children: HashMap<String, ModId>,
    pub(crate) scope: Scope,
}

/// One definition: an item, a method or an associated constant.
pub(crate) struct Def<'a> {
    pub(crate) module: ModId,
    pub(crate) kind: Kind,
    pub(crate) name: String,
    /// The type or trait a method belongs to.
    pub(crate) owner: Option<DefId>,
    /// The written return type, until [`Crate::resolve_signatures`] reads it.
    pub(crate) ret_syn: Option<&'a Type>,
    pub(crate) ret: Ty,
    /// Whether a method takes `self`.
    pub(crate) receiver: bool,
    /// The first and last line of a function with a body.
    pub(crate) lines: Option<(usize, usize)>,
}

/// A function body to walk.
pub(crate) struct Body<'a> {
    pub(crate) module: ModId,
    pub(crate) self_ty: Option<DefId>,
    pub(crate) sig: &'a Signature,
    pub(crate) block: &'a Block,
}

/// A struct, enum or alias, whose field and variant types are walked.
pub(crate) struct TypeItem<'a> {
    pub(crate) module: ModId,
    pub(crate) def: DefId,
    pub(crate) item: &'a Item,
}

/// A constant or static, whose type and value are walked.
pub(crate) struct ConstItem<'a> {
    pub(crate) module: ModId,
    pub(crate) ty: &'a Type,
    pub(crate) expr: &'a Expr,
}

/// An `impl` block, read once every module is loaded.
pub(crate) struct ImplItem<'a> {
    pub(crate) module: ModId,
    pub(crate) item: &'a syn::ItemImpl,
}

/// A macro invoked where an item may stand, whose arguments are read.
pub(crate) struct MacroItem<'a> {
    pub(crate) module: ModId,
    pub(crate) item: &'a syn::ItemMacro,
}

/// The analyser crate as the guard reads it.
#[derive(Default)]
pub(crate) struct Crate<'a> {
    /// Unit names, in order of first appearance; a module's `unit` indexes this.
    pub(crate) units: Vec<String>,
    pub(crate) modules: Vec<Module>,
    pub(crate) defs: Vec<Def<'a>>,
    /// `(type, method name)` to the method; the first definition wins.
    pub(crate) methods: HashMap<(DefId, String), DefId>,
    /// The methods that take `self`, by name.
    pub(crate) by_name: HashMap<String, Vec<DefId>>,
    pub(crate) fields: HashMap<(DefId, String), Ty>,
    pub(crate) field_syn: Vec<(DefId, String, &'a Type, ModId)>,
    pub(crate) variants: HashMap<DefId, HashSet<String>>,
    pub(crate) aliases: HashMap<DefId, (ModId, &'a Type)>,
    pub(crate) bodies: Vec<Body<'a>>,
    pub(crate) type_items: Vec<TypeItem<'a>>,
    pub(crate) consts: Vec<ConstItem<'a>>,
    pub(crate) impls: Vec<ImplItem<'a>>,
    pub(crate) macros: Vec<MacroItem<'a>>,
    /// `macro_rules!` definitions by their [`DefId`], for reading calls to them.
    pub(crate) macro_rules: HashMap<DefId, &'a syn::ItemMacro>,
    /// Files no `mod` declaration reaches.
    pub(crate) orphans: Vec<String>,
    /// Names of crates a path may start with.
    pub(crate) externs: HashSet<String>,
    /// Method names never matched by name alone: they belong to the standard
    /// library or to another crate.
    pub(crate) foreign_methods: HashSet<String>,
    /// How many paths have been resolved, so a test can show the work stays small.
    pub(crate) resolutions: std::cell::Cell<u64>,
    /// The family roots, from the table.
    families: Vec<String>,
    /// Files reached by a declaration, including those under `#[cfg(test)]`.
    reached: HashSet<String>,
}

/// Whether `attrs` hold a `#[test]`, or a `#[cfg(..)]` that holds only when testing:
/// `test`, or `all(..)` with `test` among its parts. `any(test, ..)` and `not(test)` do
/// not: the item is built outside tests too.
pub(crate) fn is_test_only(attrs: &[Attribute]) -> bool {
    attrs.iter().any(|a| {
        let path = a.path();
        if path.is_ident("test") {
            return true;
        }
        path.is_ident("cfg")
            && match &a.meta {
                syn::Meta::List(list) => list
                    .parse_args_with(Punctuated::<syn::Meta, Token![,]>::parse_terminated)
                    .is_ok_and(|args| args.iter().any(cfg_needs_test)),
                _ => false,
            }
    })
}

/// Whether a `cfg` predicate is true only when testing.
fn cfg_needs_test(predicate: &syn::Meta) -> bool {
    match predicate {
        syn::Meta::Path(p) => p.is_ident("test"),
        syn::Meta::List(list) if list.path.is_ident("all") => list
            .parse_args_with(Punctuated::<syn::Meta, Token![,]>::parse_terminated)
            .is_ok_and(|parts| parts.iter().any(cfg_needs_test)),
        _ => false,
    }
}

/// The `Item`'s attributes, where it has them.
pub(crate) fn item_attrs(item: &Item) -> &[Attribute] {
    match item {
        Item::Const(i) => &i.attrs,
        Item::Enum(i) => &i.attrs,
        Item::Fn(i) => &i.attrs,
        Item::Impl(i) => &i.attrs,
        Item::Macro(i) => &i.attrs,
        Item::Mod(i) => &i.attrs,
        Item::Static(i) => &i.attrs,
        Item::Struct(i) => &i.attrs,
        Item::Trait(i) => &i.attrs,
        Item::Type(i) => &i.attrs,
        Item::Use(i) => &i.attrs,
        _ => &[],
    }
}

/// `use` paths: the names a tree brings in, each with its full path, and its globs.
pub(crate) fn use_tree(
    tree: &syn::UseTree,
    prefix: &mut Vec<String>,
    names: &mut Vec<(String, Vec<String>)>,
    globs: &mut Vec<Vec<String>>,
) {
    match tree {
        syn::UseTree::Path(p) => {
            prefix.push(p.ident.to_string());
            use_tree(&p.tree, prefix, names, globs);
            prefix.pop();
        }
        syn::UseTree::Name(n) => {
            let name = n.ident.to_string();
            if name == "self" {
                names.push((prefix.last().cloned().unwrap_or_default(), prefix.clone()));
            } else {
                let mut path = prefix.clone();
                path.push(name.clone());
                names.push((name, path));
            }
        }
        syn::UseTree::Rename(r) => {
            let mut path = prefix.clone();
            if r.ident != "self" {
                path.push(r.ident.to_string());
            }
            names.push((r.rename.to_string(), path));
        }
        syn::UseTree::Glob(_) => globs.push(prefix.clone()),
        syn::UseTree::Group(g) => {
            for t in &g.items {
                use_tree(t, prefix, names, globs);
            }
        }
    }
}

/// The module name of a file: `values/calls.rs` is `values/calls`, `a/mod.rs` is `a`.
fn file_stem(file: &str) -> &str {
    let stem = file.strip_suffix(".rs").unwrap_or(file);
    stem.strip_suffix("/mod").unwrap_or(stem)
}

impl<'a> Crate<'a> {
    /// Reads `files` (path under `src`, parsed). `families` are the units that hold
    /// their private children. Starts at `lib.rs`.
    pub(crate) fn load(files: &'a BTreeMap<String, syn::File>, families: &[String]) -> Self {
        let mut krate = Crate {
            families: families.to_vec(),
            externs: ["std", "core", "alloc"].map(String::from).into(),
            ..Crate::default()
        };
        if files.contains_key("lib.rs") {
            krate.load_file(files, "lib.rs", Vec::new(), None);
        }
        krate.orphans = files
            .keys()
            .filter(|f| !krate.reached.contains(*f))
            .cloned()
            .collect();
        krate
    }

    /// The unit a file belongs to: its own name, or the family root above it.
    fn unit_of(&mut self, file: &str) -> usize {
        let name = file_stem(file);
        let unit = self
            .families
            .iter()
            .filter(|f| name == f.as_str() || name.starts_with(&format!("{f}/")))
            .max_by_key(|f| f.len())
            .map_or(name, String::as_str)
            .to_string();
        match self.units.iter().position(|u| *u == unit) {
            Some(i) => i,
            None => {
                self.units.push(unit);
                self.units.len() - 1
            }
        }
    }

    /// What a write in module `m` is counted under: its unit, but its file in [`LOWER`],
    /// which is one unit for its dependencies alone.
    pub(crate) fn writer_of(&self, m: ModId) -> &str {
        let module = &self.modules[m];
        match self.units[module.unit].as_str() {
            LOWER => file_stem(&module.file),
            unit => unit,
        }
    }

    fn new_module(
        &mut self,
        path: Vec<String>,
        file: &str,
        parent: Option<ModId>,
        name: Option<&str>,
        inline: bool,
    ) -> ModId {
        let unit = self.unit_of(file);
        let file_depth = match (inline, parent) {
            (true, Some(p)) => self.modules[p].file_depth,
            _ => path.len(),
        };
        let id = self.modules.len();
        self.modules.push(Module {
            path,
            file: file.to_string(),
            file_depth,
            unit,
            parent,
            items: HashMap::new(),
            macros: HashMap::new(),
            children: HashMap::new(),
            scope: Scope::default(),
        });
        if let (Some(p), Some(name)) = (parent, name) {
            self.modules[p].children.insert(name.to_string(), id);
        }
        id
    }

    fn load_file(
        &mut self,
        files: &'a BTreeMap<String, syn::File>,
        file: &str,
        path: Vec<String>,
        parent: Option<(ModId, &str)>,
    ) {
        self.reached.insert(file.to_string());
        let id = self.new_module(path, file, parent.map(|p| p.0), parent.map(|p| p.1), false);
        self.collect(files, id, &files[file].items);
    }

    /// The file of `mod name;` declared in module `m`, if it exists.
    fn child_file(
        &self,
        files: &BTreeMap<String, syn::File>,
        m: ModId,
        name: &str,
    ) -> Option<String> {
        let module = &self.modules[m];
        let stem = file_stem(&module.file);
        let own = module.file.rsplit('/').next().unwrap_or("");
        let mut dir = if matches!(own, "lib.rs" | "mod.rs" | "main.rs") {
            module
                .file
                .rsplit_once('/')
                .map_or(String::new(), |(d, _)| d.to_string())
        } else {
            stem.to_string()
        };
        // An inline module's children sit in a directory of its name.
        for seg in &module.path[module.file_depth..] {
            dir = if dir.is_empty() {
                seg.clone()
            } else {
                format!("{dir}/{seg}")
            };
        }
        let prefix = if dir.is_empty() {
            String::new()
        } else {
            format!("{dir}/")
        };
        [
            format!("{prefix}{name}.rs"),
            format!("{prefix}{name}/mod.rs"),
        ]
        .into_iter()
        .find(|f| files.contains_key(f))
    }

    /// Marks `file` and everything beneath it as reached: it is test code.
    fn reach_test_subtree(&mut self, files: &BTreeMap<String, syn::File>, file: &str) {
        let dir = format!("{}/", file_stem(file));
        for f in files.keys() {
            if f == file || f.starts_with(&dir) {
                self.reached.insert(f.clone());
            }
        }
    }

    pub(crate) fn add_def(
        &mut self,
        module: ModId,
        kind: Kind,
        name: &str,
        owner: Option<DefId>,
    ) -> DefId {
        self.defs.push(Def {
            module,
            kind,
            name: name.to_string(),
            owner,
            ret_syn: None,
            ret: Ty::Unknown,
            receiver: false,
            lines: None,
        });
        self.defs.len() - 1
    }

    pub(crate) fn add_fn(
        &mut self,
        module: ModId,
        kind: Kind,
        name: &str,
        owner: Option<DefId>,
        sig: &'a Signature,
        block: Option<&'a Block>,
    ) -> DefId {
        let id = self.add_def(module, kind, name, owner);
        if let syn::ReturnType::Type(_, t) = &sig.output {
            self.defs[id].ret_syn = Some(t);
        }
        self.defs[id].receiver = sig.receiver().is_some();
        if let Some(b) = block {
            self.defs[id].lines = Some((
                sig.fn_token.span.start().line,
                b.brace_token.span.close().end().line,
            ));
        }
        id
    }

    fn collect(
        &mut self,
        files: &'a BTreeMap<String, syn::File>,
        module: ModId,
        items: &'a [Item],
    ) {
        for item in items {
            if is_test_only(item_attrs(item)) {
                if let Item::Mod(m) = item
                    && m.content.is_none()
                    && let Some(f) = self.child_file(files, module, &m.ident.to_string())
                {
                    self.reach_test_subtree(files, &f);
                }
                continue;
            }
            self.collect_item(files, module, item);
        }
    }

    fn collect_item(
        &mut self,
        files: &'a BTreeMap<String, syn::File>,
        module: ModId,
        item: &'a Item,
    ) {
        match item {
            Item::Mod(m) => {
                let name = m.ident.to_string();
                let mut path = self.modules[module].path.clone();
                path.push(name.clone());
                if let Some((_, items)) = &m.content {
                    let file = self.modules[module].file.clone();
                    let id = self.new_module(path, &file, Some(module), Some(&name), true);
                    self.collect(files, id, items);
                } else if let Some(file) = self.child_file(files, module, &name) {
                    self.load_file(files, &file, path, Some((module, &name)));
                }
            }
            Item::Use(u) => {
                let mut names = Vec::new();
                let mut globs = Vec::new();
                use_tree(&u.tree, &mut Vec::new(), &mut names, &mut globs);
                let m = &mut self.modules[module];
                for (name, path) in names {
                    m.scope.imports.insert(name, path);
                }
                m.scope.globs.extend(globs);
            }
            Item::Fn(f) => {
                let id = self.add_fn(
                    module,
                    Kind::Fn,
                    &f.sig.ident.to_string(),
                    None,
                    &f.sig,
                    Some(&f.block),
                );
                self.modules[module]
                    .items
                    .insert(f.sig.ident.to_string(), id);
                self.bodies.push(Body {
                    module,
                    self_ty: None,
                    sig: &f.sig,
                    block: &f.block,
                });
            }
            Item::Struct(s) => {
                let id = self.add_def(module, Kind::Struct, &s.ident.to_string(), None);
                self.modules[module].items.insert(s.ident.to_string(), id);
                for (i, f) in s.fields.iter().enumerate() {
                    if is_test_only(&f.attrs) {
                        continue;
                    }
                    let name = f
                        .ident
                        .as_ref()
                        .map_or_else(|| i.to_string(), ToString::to_string);
                    self.field_syn.push((id, name, &f.ty, module));
                }
                self.type_items.push(TypeItem {
                    module,
                    def: id,
                    item,
                });
            }
            Item::Enum(e) => {
                let id = self.add_def(module, Kind::Enum, &e.ident.to_string(), None);
                self.modules[module].items.insert(e.ident.to_string(), id);
                self.variants
                    .insert(id, e.variants.iter().map(|v| v.ident.to_string()).collect());
                self.type_items.push(TypeItem {
                    module,
                    def: id,
                    item,
                });
            }
            Item::Const(c) => {
                let id = self.add_def(module, Kind::Const, &c.ident.to_string(), None);
                self.modules[module].items.insert(c.ident.to_string(), id);
                self.defs[id].ret_syn = Some(&c.ty);
                self.consts.push(ConstItem {
                    module,
                    ty: &c.ty,
                    expr: &c.expr,
                });
            }
            Item::Static(c) => {
                let id = self.add_def(module, Kind::Const, &c.ident.to_string(), None);
                self.modules[module].items.insert(c.ident.to_string(), id);
                self.defs[id].ret_syn = Some(&c.ty);
                self.consts.push(ConstItem {
                    module,
                    ty: &c.ty,
                    expr: &c.expr,
                });
            }
            Item::Type(t) => {
                let id = self.add_def(module, Kind::Alias, &t.ident.to_string(), None);
                self.modules[module].items.insert(t.ident.to_string(), id);
                self.aliases.insert(id, (module, &t.ty));
                self.type_items.push(TypeItem {
                    module,
                    def: id,
                    item,
                });
            }
            Item::Trait(t) => {
                let id = self.add_def(module, Kind::Trait, &t.ident.to_string(), None);
                self.modules[module].items.insert(t.ident.to_string(), id);
                for ti in &t.items {
                    let syn::TraitItem::Fn(f) = ti else { continue };
                    if is_test_only(&f.attrs) {
                        continue;
                    }
                    let name = f.sig.ident.to_string();
                    let mid = self.add_fn(
                        module,
                        Kind::Method,
                        &name,
                        Some(id),
                        &f.sig,
                        f.default.as_ref(),
                    );
                    self.methods.insert((id, name.clone()), mid);
                    if f.sig.receiver().is_some() {
                        self.by_name.entry(name).or_default().push(mid);
                    }
                    if let Some(b) = &f.default {
                        self.bodies.push(Body {
                            module,
                            self_ty: Some(id),
                            sig: &f.sig,
                            block: b,
                        });
                    }
                }
                self.type_items.push(TypeItem {
                    module,
                    def: id,
                    item,
                });
            }
            Item::Impl(i) => self.impls.push(ImplItem { module, item: i }),
            Item::Macro(m) => self.collect_macro(module, m),
            _ => {}
        }
    }

    /// A `macro_rules!` definition is an item; `thread_local!` makes statics; the
    /// one macro that makes a type is named in `GENERATED_TYPES`.
    fn collect_macro(&mut self, module: ModId, m: &'a syn::ItemMacro) {
        if let Some(ident) = &m.ident {
            let name = ident.to_string();
            let id = self.add_def(module, Kind::Macro, &name, None);
            // A second `macro_rules!` of the same name in one module shadows the first
            // only textually after it; drop its arm list so calls fall back to scanning
            // their arguments instead of trusting the final definition.
            if let Some(prev) = self.modules[module].macros.insert(name, id) {
                self.macro_rules.remove(&prev);
            } else {
                self.macro_rules.insert(id, m);
            }
            // The rules are read as tokens where the macro is defined.
            self.macros.push(MacroItem { module, item: m });
            return;
        }
        let name = m
            .mac
            .path
            .segments
            .last()
            .map(|s| s.ident.to_string())
            .unwrap_or_default();
        if !GENERATED_TYPES.iter().any(|(mac, _)| *mac == name) {
            self.macros.push(MacroItem { module, item: m });
        }
        if let Some((_, ty)) = GENERATED_TYPES.iter().find(|(mac, _)| *mac == name) {
            let id = self.add_def(module, Kind::Enum, ty, None);
            self.modules[module].items.insert((*ty).to_string(), id);
            self.variants.insert(id, HashSet::new());
        } else if name == "thread_local" {
            let tokens: Vec<proc_macro2::TokenTree> = m.mac.tokens.clone().into_iter().collect();
            for pair in tokens.windows(2) {
                if let (proc_macro2::TokenTree::Ident(a), proc_macro2::TokenTree::Ident(b)) =
                    (&pair[0], &pair[1])
                    && a == "static"
                {
                    let id = self.add_def(module, Kind::Const, &b.to_string(), None);
                    self.modules[module].items.insert(b.to_string(), id);
                }
            }
        }
    }
}

/// A macro that defines a type, with the type it defines. A macro's expansion is
/// not read, so the guard is told of each one.
pub(crate) const GENERATED_TYPES: &[(&str, &str)] = &[("written_forms", "WrittenForm")];
