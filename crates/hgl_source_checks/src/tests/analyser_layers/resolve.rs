//! The guard's second step: what a name written in a module stands for.
//!
//! A path is followed as Rust follows it: `crate`, `self`, `super` and `Self`, a
//! module's own items and children, its `use` imports and globs, and a re-export to
//! the file that defines the thing. A type written in a signature or field is read
//! to the definition it names, so a method call on a value of that type can be
//! charged to the file whose `impl` defines the method.

use super::model::{Crate, DefId, Kind, LOWER, ModId, Scope, Ty};

/// What a path stands for.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Res {
    Module(ModId),
    Def(DefId),
    /// A crate other than this one, or the standard library.
    Extern,
    None,
}

/// Standard wrappers a type is looked through to the type inside.
const TRANSPARENT: &[&str] = &["Rc", "Arc", "Box", "Cow", "Ref", "RefMut"];
/// Standard containers whose element type the guard follows.
const CONTAINERS: &[&str] = &[
    "Option", "Result", "RefCell", "Cell", "OnceCell", "OnceLock", "Vec", "HashSet", "BTreeSet",
    "VecDeque", "HashMap", "BTreeMap",
];
/// Types of the standard library that a bare name stands for.
const PRIMITIVES: &[&str] = &[
    "String", "str", "bool", "char", "u8", "u16", "u32", "u64", "u128", "usize", "i8", "i16",
    "i32", "i64", "i128", "isize", "f32", "f64", "PathBuf", "Path", "Range", "Duration",
    "Ordering",
];

/// The deepest chain of imports and globs followed; a loop ends here.
const DEPTH: u32 = 24;

impl<'a> Crate<'a> {
    /// Where `name` leads in module `m`: its own item or child (or macro when `macro_ns`),
    /// an import, a glob.
    fn lookup_in_module_ns(&self, m: ModId, name: &str, macro_ns: bool, depth: u32) -> Res {
        if depth > DEPTH {
            return Res::None;
        }
        let module = &self.modules[m];
        if macro_ns {
            if let Some(&d) = module.macros.get(name) {
                return Res::Def(d);
            }
        } else {
            if let Some(&d) = module.items.get(name) {
                return Res::Def(d);
            }
            if let Some(&c) = module.children.get(name) {
                return Res::Module(c);
            }
        }
        if let Some(path) = module.scope.imports.get(name) {
            let (res, used) = self.resolve_from_ns(m, None, &[], path, macro_ns, depth + 1);
            if matches!(res, Res::Extern) || (used == path.len() && !matches!(res, Res::None)) {
                return res;
            }
        }
        for glob in &module.scope.globs {
            if let Some(res) = self.through_glob(m, None, &[], glob, name, macro_ns, depth) {
                return res;
            }
        }
        Res::None
    }

    /// `name` through the glob `use glob::*` written in module `m`.
    #[allow(clippy::too_many_arguments)]
    fn through_glob(
        &self,
        m: ModId,
        self_ty: Option<DefId>,
        overlays: &[Scope],
        glob: &[String],
        name: &str,
        macro_ns: bool,
        depth: u32,
    ) -> Option<Res> {
        let (res, used) = self.resolve_from(m, self_ty, overlays, glob, depth + 1);
        if used != glob.len() {
            return None;
        }
        match res {
            Res::Module(g) if g != m => {
                let found = self.lookup_in_module_ns(g, name, macro_ns, depth + 1);
                (!matches!(found, Res::None)).then_some(found)
            }
            Res::Def(d) if !macro_ns && self.variants.get(&d).is_some_and(|v| v.contains(name)) => {
                Some(Res::Def(d))
            }
            _ => None,
        }
    }

    /// Resolves the first segment of a path written in module `m`: a name in a
    /// block's own `use` (`overlays`), then in the module.
    fn first_segment(
        &self,
        m: ModId,
        self_ty: Option<DefId>,
        overlays: &[Scope],
        name: &str,
        macro_ns: bool,
        depth: u32,
    ) -> Res {
        // A block's `use` paths are read as that block sees them, and no deeper: an
        // import sees the blocks around it and the imports beside it (`use a; use a::b;`),
        // a glob the blocks around it and the imports beside it, but not the globs beside
        // it. So a block's globs are not tried against one another, which would grow with
        // every glob, and a `use` of an inner block does not change what an outer block's
        // `use` means. `Self` is the `impl`'s type.
        for (i, overlay) in overlays.iter().enumerate().rev() {
            if let Some(path) = overlay.imports.get(name) {
                let (res, used) =
                    self.resolve_from_ns(m, self_ty, &overlays[..=i], path, macro_ns, depth + 1);
                if used == path.len() && !matches!(res, Res::None) {
                    return res;
                }
            }
            if overlay.globs.is_empty() {
                continue;
            }
            // The blocks around, then this block's imports with its globs left off.
            let mut seen: Vec<Scope> = overlays[..i].to_vec();
            seen.push(Scope {
                imports: overlay.imports.clone(),
                globs: Vec::new(),
            });
            for glob in &overlay.globs {
                if let Some(res) = self.through_glob(m, self_ty, &seen, glob, name, macro_ns, depth)
                {
                    return res;
                }
            }
        }
        let found = self.lookup_in_module_ns(m, name, macro_ns, depth + 1);
        if !matches!(found, Res::None) {
            return found;
        }
        // A crate's name is seen from every module, not from the root alone.
        if !macro_ns
            && name == LOWER
            && let Some(&lower) = self.modules[0].children.get(name)
        {
            return Res::Module(lower);
        }
        if self.externs.contains(name) {
            return Res::Extern;
        }
        found
    }

    /// Resolves `segs`, written in module `m` in an `impl` of `self_ty`. Returns the
    /// result and how many segments it used up.
    pub(crate) fn resolve_from(
        &self,
        m: ModId,
        self_ty: Option<DefId>,
        overlays: &[Scope],
        segs: &[String],
        depth: u32,
    ) -> (Res, usize) {
        self.resolve_from_ns(m, self_ty, overlays, segs, false, depth)
    }

    /// Resolves a macro invocation path `segs` in the macro namespace.
    pub(crate) fn resolve_macro_from(
        &self,
        m: ModId,
        self_ty: Option<DefId>,
        overlays: &[Scope],
        segs: &[String],
        depth: u32,
    ) -> (Res, usize) {
        self.resolve_from_ns(m, self_ty, overlays, segs, true, depth)
    }

    fn resolve_from_ns(
        &self,
        m: ModId,
        self_ty: Option<DefId>,
        overlays: &[Scope],
        segs: &[String],
        macro_ns: bool,
        depth: u32,
    ) -> (Res, usize) {
        self.resolutions.set(self.resolutions.get() + 1);
        if segs.is_empty() || depth > DEPTH {
            return (Res::None, 0);
        }
        let first_macro = macro_ns && segs.len() == 1;
        let mut cur = match segs[0].as_str() {
            "crate" => Res::Module(0),
            "self" => Res::Module(m),
            "super" => self.modules[m].parent.map_or(Res::None, Res::Module),
            "Self" => self_ty.map_or(Res::None, Res::Def),
            name => self.first_segment(m, self_ty, overlays, name, first_macro, depth),
        };
        for (i, seg) in segs.iter().enumerate().skip(1) {
            let last_macro = macro_ns && i + 1 == segs.len();
            match cur {
                Res::Module(x) => {
                    cur = if seg == "super" {
                        self.modules[x].parent.map_or(Res::None, Res::Module)
                    } else {
                        self.lookup_in_module_ns(x, seg, last_macro, depth + 1)
                    };
                    if matches!(cur, Res::None) {
                        return (Res::None, i);
                    }
                }
                Res::Def(d) if !last_macro => {
                    let d = self.alias_target(d);
                    // `Type::method` or `Type::CONSTANT`; any other segment is a variant.
                    return match self.methods.get(&(d, seg.clone())) {
                        Some(&method) => (Res::Def(method), i + 1),
                        None => (Res::Def(d), i + 1),
                    };
                }
                Res::Def(_) => return (Res::None, i),
                Res::Extern => return (Res::Extern, segs.len()),
                Res::None => return (Res::None, i),
            }
        }
        (cur, segs.len())
    }

    /// The type an alias stands for; any other definition is itself.
    fn alias_target(&self, d: DefId) -> DefId {
        if let Some(&(m, ty)) = self.aliases.get(&d)
            && let Ty::Def(x) = self.ty_of(m, None, &[], ty)
            && x != d
        {
            return x;
        }
        d
    }

    /// What a written type is, as far as the guard follows it.
    pub(crate) fn ty_of(
        &self,
        m: ModId,
        self_ty: Option<DefId>,
        overlays: &[Scope],
        t: &syn::Type,
    ) -> Ty {
        match t {
            syn::Type::Reference(r) => self.ty_of(m, self_ty, overlays, &r.elem),
            syn::Type::Paren(p) => self.ty_of(m, self_ty, overlays, &p.elem),
            syn::Type::Group(p) => self.ty_of(m, self_ty, overlays, &p.elem),
            syn::Type::Slice(s) => Ty::Wrap(
                "Vec".into(),
                vec![self.ty_of(m, self_ty, overlays, &s.elem)],
            ),
            syn::Type::Array(s) => Ty::Wrap(
                "Vec".into(),
                vec![self.ty_of(m, self_ty, overlays, &s.elem)],
            ),
            syn::Type::Path(p) if p.qself.is_none() => self.path_ty(m, self_ty, overlays, &p.path),
            _ => Ty::Unknown,
        }
    }

    fn path_ty(
        &self,
        m: ModId,
        self_ty: Option<DefId>,
        overlays: &[Scope],
        path: &syn::Path,
    ) -> Ty {
        let segs: Vec<String> = path.segments.iter().map(|s| s.ident.to_string()).collect();
        let last = path.segments.last().expect("a path has a segment");
        let args: Vec<Ty> = match &last.arguments {
            syn::PathArguments::AngleBracketed(a) => a
                .args
                .iter()
                .filter_map(|g| match g {
                    syn::GenericArgument::Type(t) => Some(self.ty_of(m, self_ty, overlays, t)),
                    _ => None,
                })
                .collect(),
            _ => Vec::new(),
        };
        let name = last.ident.to_string();
        let (res, used) = self.resolve_from(m, self_ty, overlays, &segs, 0);
        if let (Res::Def(d), true) = (res, used == segs.len()) {
            if self.defs[d].kind.is_type() {
                return Ty::Def(d);
            }
            return match self.aliases.get(&d) {
                Some(&(am, at)) => self.ty_of(am, None, &[], at),
                None => Ty::Unknown,
            };
        }
        let wrapper = TRANSPARENT.contains(&name.as_str()) || CONTAINERS.contains(&name.as_str());
        if matches!(res, Res::Extern) && !wrapper {
            return Ty::Extern;
        }
        if segs.len() == 1 && PRIMITIVES.contains(&name.as_str()) {
            return Ty::Extern;
        }
        if TRANSPARENT.contains(&name.as_str()) {
            return args.into_iter().next().unwrap_or(Ty::Unknown);
        }
        if CONTAINERS.contains(&name.as_str()) {
            return Ty::Wrap(name, args);
        }
        Ty::Unknown
    }

    /// Reads every `impl`: its methods belong to the type it is for. A method of
    /// a trait's `impl` is not found by name alone.
    pub(crate) fn register_impls(&mut self) {
        let impls = std::mem::take(&mut self.impls);
        for im in &impls {
            let owner = match self.ty_of(im.module, None, &[], &im.item.self_ty) {
                Ty::Def(d) => Some(d),
                _ => None,
            };
            let in_trait = im.item.trait_.is_some();
            for ii in &im.item.items {
                match ii {
                    syn::ImplItem::Fn(f) if !super::model::is_test_only(&f.attrs) => {
                        let name = f.sig.ident.to_string();
                        let id = self.add_fn(
                            im.module,
                            Kind::Method,
                            &name,
                            owner,
                            &f.sig,
                            Some(&f.block),
                        );
                        self.bodies.push(super::model::Body {
                            module: im.module,
                            self_ty: owner,
                            sig: &f.sig,
                            block: &f.block,
                        });
                        if let Some(t) = owner {
                            if in_trait {
                                self.methods.entry((t, name.clone())).or_insert(id);
                            } else {
                                // An inherent method hides a trait's of the same name.
                                self.methods.insert((t, name.clone()), id);
                            }
                            if f.sig.receiver().is_some() && !in_trait {
                                self.by_name.entry(name).or_default().push(id);
                            }
                        }
                    }
                    syn::ImplItem::Const(c) if !super::model::is_test_only(&c.attrs) => {
                        if let Some(t) = owner {
                            let id =
                                self.add_def(im.module, Kind::Const, &c.ident.to_string(), Some(t));
                            self.defs[id].ret_syn = Some(&c.ty);
                            self.methods.entry((t, c.ident.to_string())).or_insert(id);
                        }
                    }
                    _ => {}
                }
            }
        }
        self.impls = impls;
    }

    /// Reads the written type of every field, return value and constant.
    pub(crate) fn resolve_signatures(&mut self) {
        let fields = std::mem::take(&mut self.field_syn);
        for (def, name, ty, module) in &fields {
            let t = self.ty_of(*module, Some(*def), &[], ty);
            self.fields.insert((*def, name.clone()), t);
        }
        self.field_syn = fields;
        for i in 0..self.defs.len() {
            if let Some(ty) = self.defs[i].ret_syn {
                let (module, owner) = (self.defs[i].module, self.defs[i].owner);
                self.defs[i].ret = self.ty_of(module, owner, &[], ty);
            }
        }
    }
}
