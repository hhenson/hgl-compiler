//! The guard's third step: read each function body and record what it uses.
//!
//! A *use* is one place where code in one unit names something another unit
//! defines. Three kinds are seen:
//!
//! - a path (`crate::values::Typer`, a name imported with `use`, `Self::new`), followed
//!   through any re-export to the file that defines the thing;
//! - a method called on `self`, or on a value whose type is declared (a parameter, a
//!   field, a function's return), charged to the file whose `impl` defines the method;
//! - a method called on a value of unknown type, charged only when every method of
//!   that name in the crate is defined in one unit.
//!
//! Types are followed through `let`, patterns, loops, `?` and the usual `Option`,
//! `Result`, `Vec` and map accessors, and no further: the rest is the third kind.
//! A field assigned, or changed through a method such as `push`, is also recorded.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use proc_macro2::{Delimiter, TokenStream, TokenTree};
use syn::parse::Parser;
use syn::punctuated::Punctuated;
use syn::visit::{self, Visit};
use syn::{Expr, Pat, Token};

use super::model::{Crate, DefId, Kind, ModId, Scope, Ty, is_test_only, item_attrs};
use super::resolve::Res;

/// Method names of the standard library, never matched by name alone.
const STD_METHODS: &[&str] = &[
    "len",
    "is_empty",
    "get",
    "get_mut",
    "insert",
    "push",
    "pop",
    "iter",
    "iter_mut",
    "into_iter",
    "clone",
    "contains",
    "contains_key",
    "remove",
    "extend",
    "map",
    "filter",
    "any",
    "all",
    "find",
    "next",
    "collect",
    "unwrap",
    "expect",
    "as_ref",
    "as_mut",
    "take",
    "replace",
    "is_some",
    "is_none",
    "first",
    "last",
    "keys",
    "values",
    "into_keys",
    "entry",
    "clear",
    "retain",
    "sort",
    "to_string",
    "as_str",
    "eq",
    "ne",
    "cmp",
    "fmt",
    "hash",
    "default",
    "from",
    "into",
    "borrow",
    "borrow_mut",
    "push_str",
    "starts_with",
    "ends_with",
    "split",
    "join",
    "trim",
    "position",
    "count",
    "sum",
    "min",
    "max",
    "rev",
    "zip",
    "chain",
    "skip",
    "truncate",
    "drain",
    "copied",
    "cloned",
    "to_owned",
    "to_vec",
    "is_ok",
    "is_err",
    "ok",
    "err",
    "then",
    "then_some",
    "and_then",
    "or",
    "or_else",
    "reduce",
    "unwrap_or",
    "unwrap_or_default",
    "unwrap_or_else",
    "map_or",
    "map_err",
    "set",
    "with",
    "new",
    "start",
    "end",
    "index",
    "name",
    "kind",
    "at",
    "args",
    "text",
    "span",
    "parent",
    "children",
    "ty",
    "value",
    "key",
    "id",
    "add",
    "sub",
    "mul",
    "div",
    "neg",
    "not",
    "deref",
    "drop",
    "append",
    "last_mut",
    "first_mut",
    "swap",
    "reserve",
    "dedup",
    "concat",
    "lines",
    "chars",
    "bytes",
    "find_map",
    "filter_map",
    "flat_map",
    "flatten",
    "fold",
    "enumerate",
    "peekable",
    "peek",
    "step_by",
    "partial_cmp",
    "to_lowercase",
    "to_uppercase",
    "parse",
    "write",
    "read",
    "flush",
    "finish",
    "field",
    "entries",
    "abs",
    "pow",
    "signum",
    "checked_add",
    "checked_sub",
    "checked_mul",
    "checked_div",
    "get_or_insert_with",
    "get_or_init",
    "extend_from_slice",
    "split_off",
    "matches",
    "strip_prefix",
    "strip_suffix",
    "nth",
    "min_by_key",
    "max_by_key",
    "sort_by",
    "sort_by_key",
    "sort_unstable",
    "binary_search",
    "resize",
    // Of `rowan`, which the analyser reads the parser's tree through.
    "descendants",
    "descendants_with_tokens",
    "children_with_tokens",
    "ancestors",
    "siblings",
    "first_token",
    "last_token",
    "first_child",
    "last_child",
    "text_range",
    "green",
    "token_at_offset",
    "covering_element",
    "next_sibling",
    "prev_sibling",
    "preorder",
];

/// Methods that change their receiver: a field they are called on is written.
const MUTATORS: &[&str] = &[
    "push",
    "insert",
    "remove",
    "clear",
    "extend",
    "pop",
    "take",
    "retain",
    "truncate",
    "drain",
    "entry",
    "get_mut",
    "push_str",
    "append",
    "sort",
    "sort_by",
    "sort_by_key",
    "set",
    "replace",
    "borrow_mut",
    "iter_mut",
    "as_mut",
    "last_mut",
    "first_mut",
    "swap",
    "dedup",
    "resize",
    "get_or_insert_with",
    "push_back",
    "push_front",
    "pop_back",
    "pop_front",
    "extend_from_slice",
    "split_off",
    "values_mut",
    "swap_remove",
    "or_default",
    "or_insert",
    "or_insert_with",
    "reserve",
    "sort_unstable",
    "sort_unstable_by",
    "sort_unstable_by_key",
    "reverse",
    "shrink_to_fit",
    "get_or_init",
];

/// What the walk found.
#[derive(Default)]
pub(crate) struct Facts {
    /// Uses by `(unit using, unit used)`, units named by index.
    pub(crate) uses: BTreeMap<(usize, usize), u64>,
    /// The same uses by `(unit using, function using, definition used)`: what a door is
    /// matched with. The function is named as [`super::measure::called`] names one, and is
    /// empty for a use outside every function.
    pub(crate) named: BTreeMap<(usize, String, DefId), u64>,
    /// Those of `named` that call the definition: a function given by name is a use and
    /// no call, so no door covers it.
    pub(crate) calls: BTreeMap<(usize, String, DefId), u64>,
    /// For each type, what writes one of its fields, as [`Crate::writer_of`] names it.
    pub(crate) writers: BTreeMap<DefId, BTreeSet<String>>,
    /// Method calls on a value of unknown type that several units could define: not counted.
    pub(crate) left_out: u64,
    /// The length, in lines, of each function written inside another's body.
    pub(crate) nested_lengths: Vec<usize>,
}

/// The walk's walker: one per function, type or constant.
struct Walker<'c, 'a> {
    cx: &'c Crate<'a>,
    facts: &'c mut Facts,
    module: ModId,
    self_ty: Option<DefId>,
    /// The function being read, as a door names it; empty outside one.
    function: String,
    /// Local names and what is known of their types, innermost last.
    scopes: Vec<HashMap<String, Ty>>,
    /// `use` declarations of the blocks being read, innermost last.
    overlays: Vec<Scope>,
    /// Block-local `macro_rules!` names in scope, innermost last.
    macro_scopes: Vec<BTreeSet<String>>,
}

impl<'a> Crate<'a> {
    /// Walks the whole crate once.
    pub(crate) fn walk(&self) -> Facts {
        let mut facts = Facts::default();
        for b in &self.bodies {
            let mut w = Walker::new(self, &mut facts, b.module, b.self_ty);
            let owner = b.self_ty.map(|t| format!("{}::", self.defs[t].name));
            w.function = format!("{}{}", owner.unwrap_or_default(), b.sig.ident);
            w.walk_fn(b.sig, b.block);
        }
        for t in &self.type_items {
            let mut w = Walker::new(self, &mut facts, t.module, Some(t.def));
            match t.item {
                syn::Item::Trait(tr) => w.trait_header(tr),
                item => w.visit_item(item),
            }
        }
        for c in &self.consts {
            let mut w = Walker::new(self, &mut facts, c.module, None);
            w.visit_type(c.ty);
            w.infer(c.expr, false);
        }
        // The types an `impl` is for and the traits it implements.
        for im in &self.impls {
            let owner = match self.ty_of(im.module, None, &[], &im.item.self_ty) {
                Ty::Def(d) => Some(d),
                _ => None,
            };
            let mut w = Walker::new(self, &mut facts, im.module, owner);
            w.impl_outside_methods(im.item);
        }
        for m in &self.macros {
            Walker::new(self, &mut facts, m.module, None).visit_macro(&m.item.mac);
        }
        facts
    }

    /// A method name defined by the standard library or another crate.
    fn is_foreign(&self, name: &str) -> bool {
        STD_METHODS.contains(&name) || self.foreign_methods.contains(name)
    }
}

fn is_lower(s: &str) -> bool {
    s.chars()
        .next()
        .is_some_and(|c| c.is_lowercase() || c == '_')
}

fn segments(path: &syn::Path) -> Vec<String> {
    path.segments.iter().map(|s| s.ident.to_string()).collect()
}

impl<'c, 'a> Walker<'c, 'a> {
    fn new(cx: &'c Crate<'a>, facts: &'c mut Facts, module: ModId, self_ty: Option<DefId>) -> Self {
        Walker {
            cx,
            facts,
            module,
            self_ty,
            function: String::new(),
            scopes: vec![HashMap::new()],
            overlays: Vec::new(),
            macro_scopes: Vec::new(),
        }
    }

    fn unit(&self) -> usize {
        self.cx.modules[self.module].unit
    }

    /// Records that this unit uses `to`.
    fn used(&mut self, to: DefId) {
        let from = self.unit();
        let unit = self.cx.modules[self.cx.defs[to].module].unit;
        if from != unit {
            *self.facts.uses.entry((from, unit)).or_default() += 1;
            let named = (from, self.function.clone(), to);
            *self.facts.named.entry(named).or_default() += 1;
        }
    }

    /// Records that this unit calls `to`, whose use [`Self::used`] records. A call
    /// inside the unit is no dependency and is not recorded, as there.
    fn called(&mut self, to: DefId) {
        let from = self.unit();
        if from != self.cx.modules[self.cx.defs[to].module].unit {
            let call = (from, self.function.clone(), to);
            *self.facts.calls.entry(call).or_default() += 1;
        }
    }

    fn local(&self, name: &str) -> Option<&Ty> {
        self.scopes.iter().rev().find_map(|s| s.get(name))
    }

    fn bind(&mut self, name: String, ty: Ty) {
        self.scopes.last_mut().expect("a scope").insert(name, ty);
    }

    /// Records the path `segs` and returns what it names, if all of it resolved.
    fn record_path(&mut self, segs: &[String]) -> Res {
        if segs.len() == 1 && (segs[0] == "self" || self.local(&segs[0]).is_some()) {
            return Res::None;
        }
        let (res, used) = self
            .cx
            .resolve_from(self.module, self.self_ty, &self.overlays, segs, 0);
        if let Res::Def(d) = res {
            self.used(d);
        }
        if used == segs.len() { res } else { Res::None }
    }

    /// Records the macro path `segs` in the macro namespace and returns what it names.
    /// An unqualified name shadowed by a block-local `macro_rules!` resolves locally.
    fn record_macro_path(&mut self, segs: &[String]) -> Res {
        if segs.len() == 1
            && self
                .macro_scopes
                .iter()
                .any(|scope| scope.contains(&segs[0]))
        {
            return Res::None;
        }
        let (res, used) =
            self.cx
                .resolve_macro_from(self.module, self.self_ty, &self.overlays, segs, 0);
        if let Res::Def(d) = res {
            self.used(d);
        }
        if used == segs.len() { res } else { Res::None }
    }

    fn bind_pat(&mut self, p: &Pat, ty: Ty) {
        match p {
            Pat::Ident(pi) if is_lower(&pi.ident.to_string()) => {
                self.bind(pi.ident.to_string(), ty);
                if let Some((_, sub)) = &pi.subpat {
                    self.visit_pat(sub);
                }
            }
            Pat::Reference(r) => self.bind_pat(&r.pat, ty),
            Pat::Paren(r) => self.bind_pat(&r.pat, ty),
            Pat::Guard(g) => {
                self.bind_pat(&g.pat, ty);
                self.infer(&g.guard, false);
            }
            Pat::Type(pt) => {
                self.visit_type(&pt.ty);
                let t = self
                    .cx
                    .ty_of(self.module, self.self_ty, &self.overlays, &pt.ty);
                self.bind_pat(&pt.pat, t);
            }
            Pat::TupleStruct(ts)
                if ts.elems.len() == 1
                    && ts
                        .path
                        .segments
                        .last()
                        .is_some_and(|s| s.ident == "Some" || s.ident == "Ok") =>
            {
                self.visit_path(&ts.path);
                let inner = match ty {
                    Ty::Wrap(n, a) if n == "Option" || n == "Result" => {
                        a.into_iter().next().unwrap_or(Ty::Unknown)
                    }
                    _ => Ty::Unknown,
                };
                self.bind_pat(&ts.elems[0], inner);
            }
            other => self.visit_pat(other),
        }
    }

    /// What a method call on a value of type `recv` returns; records the use.
    fn call_method(&mut self, recv: &Ty, name: &str) -> Ty {
        match recv {
            Ty::Def(t) => match self.cx.methods.get(&(*t, name.to_string())) {
                Some(&m) => {
                    self.used(m);
                    self.called(m);
                    self.cx.defs[m].ret.clone()
                }
                None if matches!(
                    name,
                    "clone" | "as_ref" | "as_mut" | "borrow" | "borrow_mut" | "to_owned"
                ) =>
                {
                    recv.clone()
                }
                None => Ty::Unknown,
            },
            Ty::Wrap(wrapper, args) => wrapped_method(wrapper, args, name),
            Ty::Extern => Ty::Unknown,
            Ty::Unknown => self.method_by_name(name),
        }
    }

    /// A method on a value of unknown type: charged to the one unit that defines
    /// a method of this name, if the name is not the standard library's.
    fn method_by_name(&mut self, name: &str) -> Ty {
        if self.cx.is_foreign(name) {
            return Ty::Unknown;
        }
        let Some(found) = self.cx.by_name.get(name) else {
            return Ty::Unknown;
        };
        let first = found[0];
        let unit_of = |d: DefId| self.cx.modules[self.cx.defs[d].module].unit;
        if found.iter().any(|&d| unit_of(d) != unit_of(first)) {
            self.facts.left_out += 1;
            return Ty::Unknown;
        }
        self.used(first);
        self.called(first);
        if found.len() == 1 {
            self.cx.defs[first].ret.clone()
        } else {
            Ty::Unknown
        }
    }

    /// The type of `e`; visits everything in it. `write` says the value is assigned
    /// or borrowed mutably.
    fn infer(&mut self, e: &Expr, write: bool) -> Ty {
        match e {
            Expr::Paren(p) => self.infer(&p.expr, write),
            Expr::Group(p) => self.infer(&p.expr, write),
            Expr::Reference(r) => self.infer(&r.expr, write || r.mutability.is_some()),
            Expr::Unary(u) => {
                let t = self.infer(&u.expr, write);
                if matches!(u.op, syn::UnOp::Deref(_)) {
                    t
                } else {
                    Ty::Unknown
                }
            }
            Expr::Try(t) => match self.infer(&t.expr, write) {
                Ty::Wrap(n, a) if n == "Option" || n == "Result" => {
                    a.into_iter().next().unwrap_or(Ty::Unknown)
                }
                _ => Ty::Unknown,
            },
            Expr::Path(p) if p.qself.is_none() => self.infer_path(p),
            Expr::Path(p) => {
                let q = p.qself.as_ref().expect("a qualified path");
                self.qualified(q, &p.path, false);
                Ty::Unknown
            }
            Expr::Field(f) => self.infer_field(f, write),
            Expr::MethodCall(m) => {
                let name = m.method.to_string();
                let recv = self.infer(&m.receiver, write || MUTATORS.contains(&name.as_str()));
                if let Some(t) = &m.turbofish {
                    self.visit_angle_bracketed_generic_arguments(t);
                }
                for a in &m.args {
                    self.infer(a, false);
                }
                self.call_method(&recv, &name)
            }
            Expr::Call(c) => self.infer_call(c),
            Expr::Struct(s) => {
                if let Some(q) = &s.qself {
                    self.visit_type(&q.ty);
                }
                for seg in &s.path.segments {
                    self.visit_path_arguments(&seg.arguments);
                }
                let res = self.record_path(&segments(&s.path));
                for f in &s.fields {
                    self.infer(&f.expr, false);
                }
                if let Some(rest) = &s.rest {
                    self.infer(rest, false);
                }
                match res {
                    Res::Def(d) if matches!(self.cx.defs[d].kind, Kind::Struct | Kind::Enum) => {
                        Ty::Def(d)
                    }
                    _ => Ty::Unknown,
                }
            }
            Expr::Cast(c) => {
                self.infer(&c.expr, false);
                self.visit_type(&c.ty);
                self.cx
                    .ty_of(self.module, self.self_ty, &self.overlays, &c.ty)
            }
            Expr::Assign(a) => {
                self.infer(&a.left, true);
                self.infer(&a.right, false);
                Ty::Unknown
            }
            Expr::Binary(b) => {
                use syn::BinOp::{
                    AddAssign, BitAndAssign, BitOrAssign, BitXorAssign, DivAssign, MulAssign,
                    RemAssign, ShlAssign, ShrAssign, SubAssign,
                };
                let assign = matches!(
                    b.op,
                    AddAssign(_)
                        | SubAssign(_)
                        | MulAssign(_)
                        | DivAssign(_)
                        | RemAssign(_)
                        | BitXorAssign(_)
                        | BitAndAssign(_)
                        | BitOrAssign(_)
                        | ShlAssign(_)
                        | ShrAssign(_)
                );
                self.infer(&b.left, assign);
                self.infer(&b.right, false);
                Ty::Unknown
            }
            Expr::Index(i) => {
                let t = self.infer(&i.expr, write);
                self.infer(&i.index, false);
                match t {
                    Ty::Wrap(n, a) if n == "Vec" || n == "VecDeque" => {
                        a.into_iter().next().unwrap_or(Ty::Unknown)
                    }
                    Ty::Wrap(n, a) if n == "HashMap" || n == "BTreeMap" => {
                        a.into_iter().nth(1).unwrap_or(Ty::Unknown)
                    }
                    _ => Ty::Unknown,
                }
            }
            Expr::If(i) => {
                // A name `if let` binds is in scope for the condition and the taken branch.
                self.scopes.push(HashMap::new());
                self.infer(&i.cond, false);
                self.visit_block(&i.then_branch);
                self.scopes.pop();
                if let Some((_, other)) = &i.else_branch {
                    self.infer(other, false);
                }
                Ty::Unknown
            }
            Expr::While(w) => {
                self.scopes.push(HashMap::new());
                self.infer(&w.cond, false);
                self.visit_block(&w.body);
                self.scopes.pop();
                Ty::Unknown
            }
            Expr::Let(l) => {
                let t = self.infer(&l.expr, false);
                self.bind_pat(&l.pat, t);
                Ty::Unknown
            }
            Expr::Match(m) => {
                let t = self.infer(&m.expr, false);
                for arm in &m.arms {
                    if is_test_only(&arm.attrs) {
                        continue;
                    }
                    self.scopes.push(HashMap::new());
                    self.bind_pat(&arm.pat, t.clone());
                    self.infer(&arm.body, false);
                    self.scopes.pop();
                }
                Ty::Unknown
            }
            Expr::Closure(c) => {
                self.scopes.push(HashMap::new());
                for p in &c.inputs {
                    self.bind_pat(p, Ty::Unknown);
                }
                if let syn::ReturnType::Type(_, t) = &c.output {
                    self.visit_type(t);
                }
                self.infer(&c.body, false);
                self.scopes.pop();
                Ty::Unknown
            }
            Expr::ForLoop(f) => {
                let t = self.infer(&f.expr, false);
                self.scopes.push(HashMap::new());
                let elem = match t {
                    Ty::Wrap(n, a)
                        if matches!(n.as_str(), "Vec" | "HashSet" | "BTreeSet" | "VecDeque") =>
                    {
                        a.into_iter().next().unwrap_or(Ty::Unknown)
                    }
                    _ => Ty::Unknown,
                };
                self.bind_pat(&f.pat, elem);
                self.visit_block(&f.body);
                self.scopes.pop();
                Ty::Unknown
            }
            Expr::Block(b) => {
                self.visit_block(&b.block);
                Ty::Unknown
            }
            other => {
                visit::visit_expr(self, other);
                Ty::Unknown
            }
        }
    }

    fn infer_path(&mut self, p: &syn::ExprPath) -> Ty {
        let segs = segments(&p.path);
        if segs.len() == 1 {
            if segs[0] == "self" {
                return self.self_ty.map_or(Ty::Unknown, Ty::Def);
            }
            if let Some(t) = self.local(&segs[0]) {
                return t.clone();
            }
        }
        for s in &p.path.segments {
            self.visit_path_arguments(&s.arguments);
        }
        match self.record_path(&segs) {
            Res::Def(d) => match self.cx.defs[d].kind {
                Kind::Const => self.cx.defs[d].ret.clone(),
                Kind::Struct | Kind::Enum => Ty::Def(d),
                _ => Ty::Unknown,
            },
            _ => Ty::Unknown,
        }
    }

    fn infer_field(&mut self, f: &syn::ExprField, write: bool) -> Ty {
        let base = self.infer(&f.base, write);
        let name = match &f.member {
            syn::Member::Named(i) => i.to_string(),
            syn::Member::Unnamed(i) => i.index.to_string(),
        };
        if let Ty::Def(t) = base
            && let Some(ft) = self.cx.fields.get(&(t, name))
        {
            if write {
                let writer = self.cx.writer_of(self.module).to_string();
                self.facts.writers.entry(t).or_default().insert(writer);
            }
            return ft.clone();
        }
        Ty::Unknown
    }

    fn infer_call(&mut self, c: &syn::ExprCall) -> Ty {
        let mut ret = Ty::Unknown;
        // `(path)()` calls what `path()` does.
        let mut callee = &*c.func;
        while let Expr::Paren(syn::ExprParen { expr, .. })
        | Expr::Group(syn::ExprGroup { expr, .. }) = callee
        {
            callee = expr;
        }
        match callee {
            Expr::Path(p) if p.qself.is_none() => {
                let segs = segments(&p.path);
                for s in &p.path.segments {
                    self.visit_path_arguments(&s.arguments);
                }
                if segs.len() == 1 && self.local(&segs[0]).is_some() {
                    // A local closure.
                } else if let Res::Def(d) = self.record_path(&segs) {
                    self.called(d);
                    ret = match self.cx.defs[d].kind {
                        Kind::Fn | Kind::Method => self.cx.defs[d].ret.clone(),
                        Kind::Struct | Kind::Enum => Ty::Def(d),
                        _ => Ty::Unknown,
                    };
                } else if segs.len() == 1
                    && (segs[0] == "Some" || segs[0] == "Ok")
                    && c.args.len() == 1
                {
                    let inner = self.infer(&c.args[0], false);
                    return Ty::Wrap("Option".into(), vec![inner]);
                }
            }
            Expr::Path(p) => {
                let q = p.qself.as_ref().expect("a qualified path");
                ret = self.qualified(q, &p.path, true);
            }
            other => {
                self.infer(other, false);
            }
        }
        for a in &c.args {
            self.infer(a, false);
        }
        ret
    }

    /// Walks a function: its parameters, typed, its generics, its return type and its
    /// body, in a scope of its own.
    fn walk_fn(&mut self, sig: &syn::Signature, block: &syn::Block) {
        let outer = std::mem::replace(&mut self.scopes, vec![HashMap::new()]);
        for input in &sig.inputs {
            if let syn::FnArg::Typed(pt) = input {
                self.visit_type(&pt.ty);
                let t = self
                    .cx
                    .ty_of(self.module, self.self_ty, &self.overlays, &pt.ty);
                self.bind_pat(&pt.pat, t);
            }
        }
        self.visit_generics(&sig.generics);
        if let syn::ReturnType::Type(_, t) = &sig.output {
            self.visit_type(t);
        }
        self.visit_block(block);
        self.scopes = outer;
    }

    /// What an `impl` names besides its methods' bodies: the type, the trait, generics,
    /// associated constants and types, and macros.
    fn impl_outside_methods(&mut self, im: &syn::ItemImpl) {
        self.visit_type(&im.self_ty);
        self.visit_generics(&im.generics);
        if let Some((path, _)) = &im.trait_ {
            self.visit_path(path);
        }
        for item in &im.items {
            match item {
                syn::ImplItem::Const(c) if !is_test_only(&c.attrs) => {
                    self.visit_type(&c.ty);
                    self.infer(&c.expr, false);
                }
                syn::ImplItem::Type(t) if !is_test_only(&t.attrs) => {
                    self.visit_generics(&t.generics);
                    self.visit_type(&t.ty);
                }
                syn::ImplItem::Macro(m) if !is_test_only(&m.attrs) => self.visit_macro(&m.mac),
                _ => {}
            }
        }
    }

    /// Records the length of a function written inside another's body.
    fn note_nested(&mut self, sig: &syn::Signature, block: &syn::Block) {
        let lines = block.brace_token.span.close().end().line - sig.fn_token.span.start().line + 1;
        self.facts.nested_lengths.push(lines);
    }

    /// A path with a written type, `<Ty>::item` or `<Ty as Trait>::item`: a use of the
    /// trait's path, and of the method or constant the type's impl defines. `call` says
    /// that the item is called.
    fn qualified(&mut self, q: &syn::QSelf, path: &syn::Path, call: bool) -> Ty {
        self.visit_type(&q.ty);
        let segs = segments(path);
        let (trait_part, item) = segs.split_at(q.position.min(segs.len()));
        if !trait_part.is_empty() {
            self.record_path(trait_part);
        }
        for seg in &path.segments {
            self.visit_path_arguments(&seg.arguments);
        }
        let Some(name) = item.first() else {
            return Ty::Unknown;
        };
        let ty = self
            .cx
            .ty_of(self.module, self.self_ty, &self.overlays, &q.ty);
        match &ty {
            Ty::Def(d) => match self.cx.methods.get(&(*d, name.clone())) {
                Some(&m) => {
                    self.used(m);
                    if call {
                        self.called(m);
                    }
                    self.cx.defs[m].ret.clone()
                }
                None => Ty::Unknown,
            },
            _ => Ty::Unknown,
        }
    }

    /// What a trait names outside its default bodies (walked with the functions):
    /// generics, supertraits, signatures that have no body, associated types and constants.
    fn trait_header(&mut self, tr: &syn::ItemTrait) {
        self.visit_generics(&tr.generics);
        for bound in &tr.supertraits {
            self.visit_type_param_bound(bound);
        }
        for item in &tr.items {
            match item {
                syn::TraitItem::Fn(f) if !is_test_only(&f.attrs) && f.default.is_none() => {
                    self.visit_signature(&f.sig);
                }
                syn::TraitItem::Type(t) if !is_test_only(&t.attrs) => self.visit_trait_item_type(t),
                syn::TraitItem::Const(c) if !is_test_only(&c.attrs) => {
                    self.visit_type(&c.ty);
                    if let Some((_, value)) = &c.default {
                        self.infer(value, false);
                    }
                }
                syn::TraitItem::Macro(m) if !is_test_only(&m.attrs) => self.visit_macro(&m.mac),
                _ => {}
            }
        }
    }

    /// The names a macro's arguments use, when the arguments are not expressions.
    /// `callee` says that `ts` stands in parentheses before a call's arguments, so a
    /// path that is all of it is called: `(path)()`.
    fn scan_tokens(&mut self, ts: TokenStream, callee: bool) {
        let toks: Vec<TokenTree> = ts.into_iter().collect();
        let punct = |t: Option<&TokenTree>, c: char| matches!(t, Some(TokenTree::Punct(p)) if p.as_char() == c);
        let parenthesis = |t: Option<&TokenTree>| matches!(t, Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Parenthesis);
        let mut i = 0;
        while i < toks.len() {
            match &toks[i] {
                TokenTree::Group(g) => {
                    let called = parenthesis(toks.get(i))
                        && starts_expression(&toks[..i])
                        && (parenthesis(toks.get(i + 1)) || callee && toks.len() == 1);
                    self.scan_tokens(g.stream(), called);
                    i += 1;
                }
                TokenTree::Ident(id) => {
                    let mut segs = vec![id.to_string()];
                    let mut j = i + 1;
                    while punct(toks.get(j), ':') && punct(toks.get(j + 1), ':') {
                        if let Some(TokenTree::Ident(n)) = toks.get(j + 2) {
                            segs.push(n.to_string());
                            j += 3;
                        } else if let Some(end) = generics_end(&toks, j + 2) {
                            // `top::<T>()` calls `top`; what `T` names is used too.
                            self.scan_tokens(toks[j + 3..end].iter().cloned().collect(), false);
                            j = end + 1;
                        } else {
                            break;
                        }
                    }
                    let after_dot = is_member(&toks, i);
                    let call = parenthesis(toks.get(j)) || callee && i == 0 && j == toks.len();
                    let macro_call = punct(toks.get(j), '!')
                        && matches!(toks.get(j + 1), Some(TokenTree::Group(_)));
                    if after_dot {
                        if call && segs.len() == 1 {
                            let on_self = i >= 2
                                && matches!(&toks[i - 2], TokenTree::Ident(s) if s == "self")
                                && !is_member(&toks, i - 2);
                            let recv = if on_self {
                                self.self_ty.map_or(Ty::Unknown, Ty::Def)
                            } else {
                                Ty::Unknown
                            };
                            self.call_method(&recv, &segs[0]);
                        }
                    } else if macro_call {
                        self.record_macro_path(&segs);
                    } else if (segs.len() > 1
                        || !is_lower(&segs[0])
                        || call
                        || self.gives_function(&toks, i, j))
                        && !(segs.len() == 1
                            && matches!(segs[0].as_str(), "Some" | "None" | "Ok" | "Err" | "Self"))
                        && let Res::Def(d) = self.record_path(&segs)
                        && call
                    {
                        self.called(d);
                    }
                    i = j;
                }
                _ => i += 1,
            }
        }
    }

    /// Whether the lone name at `at`, which no call follows, gives a function as a value:
    /// `top::<T>`, or `top` where that is a function and no local. `end` is past its
    /// generic arguments. A name that the macro's own tokens bind is not known here, so
    /// one that is also a function's counts: the guard then fails and misses no use.
    fn gives_function(&self, toks: &[TokenTree], at: usize, end: usize) -> bool {
        let punct = |i: usize, c: char| matches!(toks.get(i), Some(TokenTree::Punct(p)) if p.as_char() == c);
        if end > at + 1 {
            return true;
        }
        // `$top` is the macro's. `top: x` and `top = x` name something new; `top => x`
        // can still end an expression fragment, so it is not excluded.
        let binds =
            punct(end, ':') || (punct(end, '=') && !punct(end + 1, '=') && !punct(end + 1, '>'));
        if binds || (at > 0 && punct(at - 1, '$')) {
            return false;
        }
        let name = [toks[at].to_string()];
        if self.local(&name[0]).is_some() {
            return false;
        }
        let (found, _) = self
            .cx
            .resolve_from(self.module, self.self_ty, &self.overlays, &name, 0);
        matches!(found, Res::Def(d) if self.cx.defs[d].kind == Kind::Fn)
    }

    /// Walks an invocation of a `macro_rules!` defined in this crate when one of its
    /// arms matches `tokens` without repetitions. Captured fragments never named in the
    /// arm's body (such as a discarded `$tag:ident`) are skipped, and `:expr` fragments
    /// are read as expressions. An earlier arm that uses unsupported syntax (such as a
    /// repetition) aborts arm matching and falls back for the whole invocation.
    fn visit_macro_rules_call(&mut self, rule: &syn::ItemMacro, tokens: &TokenStream) -> bool {
        let Some(arms) = macro_rule_arms(&rule.mac.tokens) else {
            return false;
        };
        let args: Vec<TokenTree> = tokens.clone().into_iter().collect();
        for arm in arms {
            let captures = match match_macro_arm(&arm.pat, &args) {
                ArmMatch::Matched(captures) => captures,
                ArmMatch::NoMatch => continue,
                ArmMatch::Unsupported => return false,
            };
            let mut used = BTreeSet::new();
            collect_metavars(&arm.body, &mut used);
            for capture in captures {
                if !used.contains(&capture.name) {
                    continue;
                }
                let stream: TokenStream = capture.tokens.into_iter().collect();
                match capture.kind.as_str() {
                    "expr" => {
                        if let Ok(expr) = syn::parse2::<Expr>(stream.clone()) {
                            self.infer(&expr, false);
                        } else {
                            self.scan_tokens(stream, false);
                        }
                    }
                    "ty" => {
                        if let Ok(ty) = syn::parse2::<syn::Type>(stream.clone()) {
                            self.visit_type(&ty);
                        } else {
                            self.scan_tokens(stream, false);
                        }
                    }
                    "path" => {
                        if let Ok(path) = syn::parse2::<syn::Path>(stream.clone()) {
                            self.visit_path(&path);
                        } else {
                            self.scan_tokens(stream, false);
                        }
                    }
                    "block" => {
                        if let Ok(block) = syn::parse2::<syn::Block>(stream.clone()) {
                            self.visit_block(&block);
                        } else {
                            self.scan_tokens(stream, false);
                        }
                    }
                    _ => self.scan_tokens(stream, false),
                }
            }
            return true;
        }
        false
    }
}

/// One `(pattern) => { body }` arm of a `macro_rules!` definition.
struct MacroArm {
    pat: Vec<TokenTree>,
    body: TokenStream,
}

/// One metavariable matched by [`match_macro_arm`].
struct Capture {
    name: String,
    kind: String,
    tokens: Vec<TokenTree>,
}

/// Outcome of matching one `macro_rules!` arm against invocation tokens.
enum ArmMatch {
    /// The arm matched and produced these captures.
    Matched(Vec<Capture>),
    /// The arm definitely does not match the invocation tokens.
    NoMatch,
    /// The arm uses syntax this matcher cannot judge reliably (such as a repetition);
    /// callers must fall back for the whole invocation rather than trying later arms.
    Unsupported,
}

/// Splits a `macro_rules!` body into `(pattern, expansion)` arms.
fn macro_rule_arms(tokens: &TokenStream) -> Option<Vec<MacroArm>> {
    let toks: Vec<TokenTree> = tokens.clone().into_iter().collect();
    let punct =
        |i: usize, c: char| matches!(toks.get(i), Some(TokenTree::Punct(p)) if p.as_char() == c);
    let mut arms = Vec::new();
    let mut i = 0;
    while i < toks.len() {
        let TokenTree::Group(pat) = toks.get(i)? else {
            return None;
        };
        if !punct(i + 1, '=') || !punct(i + 2, '>') {
            return None;
        }
        let TokenTree::Group(body) = toks.get(i + 3)? else {
            return None;
        };
        arms.push(MacroArm {
            pat: pat.stream().into_iter().collect(),
            body: body.stream(),
        });
        i += 4;
        if punct(i, ';') {
            i += 1;
        } else if i < toks.len() {
            return None;
        }
    }
    Some(arms)
}

/// Metavariable names (`$name`) referenced anywhere in a macro expansion body.
fn collect_metavars(tokens: &TokenStream, out: &mut BTreeSet<String>) {
    let toks: Vec<TokenTree> = tokens.clone().into_iter().collect();
    let mut i = 0;
    while i < toks.len() {
        match &toks[i] {
            TokenTree::Group(g) => {
                collect_metavars(&g.stream(), out);
                i += 1;
            }
            TokenTree::Punct(p) if p.as_char() == '$' => {
                if let Some(TokenTree::Ident(id)) = toks.get(i + 1) {
                    out.insert(id.to_string());
                    i += 2;
                } else {
                    i += 1;
                }
            }
            _ => i += 1,
        }
    }
}

/// Matches `args` against a repetition-free `macro_rules!` pattern, distinguishing a
/// definite mismatch from unsupported pattern syntax (such as repetitions).
fn match_macro_arm(pat: &[TokenTree], args: &[TokenTree]) -> ArmMatch {
    let mut captures = Vec::new();
    let mut pi = 0;
    let mut ai = 0;
    while pi < pat.len() {
        // A metavariable `$name:kind`; repetitions `$(...)` abort matching for the call.
        if matches!(&pat[pi], TokenTree::Punct(p) if p.as_char() == '$') {
            let (
                Some(TokenTree::Ident(name)),
                Some(TokenTree::Punct(colon)),
                Some(TokenTree::Ident(kind)),
            ) = (pat.get(pi + 1), pat.get(pi + 2), pat.get(pi + 3))
            else {
                return ArmMatch::Unsupported;
            };
            if colon.as_char() != ':' {
                return ArmMatch::Unsupported;
            }
            let kind = kind.to_string();
            pi += 4;
            let start = ai;
            match kind.as_str() {
                "ident" => {
                    if !matches!(args.get(ai), Some(TokenTree::Ident(_))) {
                        return ArmMatch::NoMatch;
                    }
                    ai += 1;
                }
                "literal" => {
                    if matches!(args.get(ai), Some(TokenTree::Punct(p)) if p.as_char() == '-') {
                        ai += 1;
                        if !matches!(args.get(ai), Some(TokenTree::Literal(_))) {
                            return ArmMatch::NoMatch;
                        }
                        ai += 1;
                    } else if matches!(args.get(ai), Some(TokenTree::Literal(_)))
                        || matches!(args.get(ai), Some(TokenTree::Ident(id)) if id == "true" || id == "false")
                    {
                        ai += 1;
                    } else {
                        return ArmMatch::NoMatch;
                    }
                }
                "tt" => {
                    if args.get(ai).is_none() {
                        return ArmMatch::NoMatch;
                    }
                    ai += 1;
                }
                "block" => {
                    if !matches!(
                        args.get(ai),
                        Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Brace
                    ) {
                        return ArmMatch::NoMatch;
                    }
                    ai += 1;
                }
                "expr" | "ty" | "path" => {
                    let Some(end) = parse_fragment_end(kind.as_str(), args, ai) else {
                        return ArmMatch::NoMatch;
                    };
                    ai = end;
                }
                _ => return ArmMatch::Unsupported,
            }
            captures.push(Capture {
                name: name.to_string(),
                kind,
                tokens: args[start..ai].to_vec(),
            });
            continue;
        }
        let Some(arg) = args.get(ai) else {
            return ArmMatch::NoMatch;
        };
        match (&pat[pi], arg) {
            (TokenTree::Ident(a), TokenTree::Ident(b)) if a == b => {}
            (TokenTree::Punct(a), TokenTree::Punct(b)) if a.as_char() == b.as_char() => {}
            (TokenTree::Literal(a), TokenTree::Literal(b)) if a.to_string() == b.to_string() => {}
            (TokenTree::Group(a), TokenTree::Group(b)) if a.delimiter() == b.delimiter() => {
                let inner_pat: Vec<TokenTree> = a.stream().into_iter().collect();
                let inner_arg: Vec<TokenTree> = b.stream().into_iter().collect();
                match match_macro_arm(&inner_pat, &inner_arg) {
                    ArmMatch::Matched(sub) => captures.extend(sub),
                    other => return other,
                }
            }
            _ => return ArmMatch::NoMatch,
        }
        pi += 1;
        ai += 1;
    }
    if ai == args.len() {
        ArmMatch::Matched(captures)
    } else {
        ArmMatch::NoMatch
    }
}

/// Parses one `:expr`, `:ty` or `:path` fragment from `args[start..]` with `syn` and
/// returns the end index in `args` after the fragment, or `None` if it does not parse.
fn parse_fragment_end(kind: &str, args: &[TokenTree], start: usize) -> Option<usize> {
    let stream: TokenStream = args[start..].iter().cloned().collect();
    let rest_len = (|input: syn::parse::ParseStream<'_>| -> syn::Result<usize> {
        match kind {
            "expr" => {
                let _: Expr = input.parse()?;
            }
            "ty" => {
                let _: syn::Type = input.parse()?;
            }
            _ => {
                let _: syn::Path = input.parse()?;
            }
        }
        let rest: TokenStream = input.parse()?;
        Ok(rest.into_iter().count())
    })
    .parse2(stream)
    .ok()?;
    let end = args.len().checked_sub(rest_len)?;
    (end > start).then_some(end)
}

/// Whether the token at `at` is a member, `a.b`. The dots of a range, `a..b`, come in
/// twos, and what follows them is an expression of its own.
fn is_member(tokens: &[TokenTree], at: usize) -> bool {
    let dot = |t: &&TokenTree| matches!(t, TokenTree::Punct(p) if p.as_char() == '.');
    tokens[..at].iter().rev().take_while(dot).count() == 1
}

/// The index of the `>` that closes the generic arguments whose `<` is at `open`, if
/// one is there. The `>` of an `->` among them closes nothing.
fn generics_end(tokens: &[TokenTree], open: usize) -> Option<usize> {
    let punct =
        |i: usize, c: char| matches!(tokens.get(i), Some(TokenTree::Punct(p)) if p.as_char() == c);
    if !punct(open, '<') {
        return None;
    }
    let mut depth = 0;
    for i in open..tokens.len() {
        if punct(i, '<') {
            depth += 1;
        } else if punct(i, '>') && !punct(i - 1, '-') {
            depth -= 1;
            if depth == 0 {
                return Some(i);
            }
        }
    }
    None
}

/// Whether parentheses after the tokens `before` start an expression, `a > (path)()`.
/// After a callee, `f(..)`, `f::<T>(..)` or `m!(..)`, they hold its arguments.
fn starts_expression(before: &[TokenTree]) -> bool {
    let keyword = |t: &TokenTree| {
        matches!(t, TokenTree::Ident(id) if matches!(
            id.to_string().as_str(),
            "return" | "break" | "if" | "while" | "match" | "in"
        ))
    };
    let Some((last, rest)) = before.split_last() else {
        return true;
    };
    match last {
        TokenTree::Punct(p) => match p.as_char() {
            '>' => !ends_turbofish(before),
            // A macro's name stands before its `!`; a negation has none.
            '!' => !matches!(rest.last(), Some(name @ TokenTree::Ident(_)) if !keyword(name)),
            '?' => false,
            _ => true,
        },
        // A block before ends a statement or gives the callee, `{ f }(path)()`.
        TokenTree::Group(g) if g.delimiter() == Delimiter::Brace => ends_statement(before),
        other => keyword(other),
    }
}

/// Whether the block that ends `tokens` ends a statement, `while a {}`, and is no value,
/// `let x = { f }`. The statements start at the last `=>`, or else with the tokens.
/// A macro can take `{ f }` there as a value or as a statement, also in braces of its
/// own, `n!{ { f }(path)() }`. Without a statement before it the answer is no: a door
/// with a call missed fails, and one with a name taken for a call would pass.
fn ends_statement(tokens: &[TokenTree]) -> bool {
    let punct = |t: &TokenTree, c: char| matches!(t, TokenTree::Punct(p) if p.as_char() == c);
    let arrow = tokens
        .windows(2)
        .rposition(|pair| punct(&pair[0], '=') && punct(&pair[1], '>'));
    let start = arrow.map_or(0, |at| at + 2);
    let written: TokenStream = tokens[start..].iter().cloned().collect();
    let Ok(statements) = syn::Block::parse_within.parse2(written) else {
        return false;
    };
    let Some((last, earlier)) = statements.split_last() else {
        return false;
    };
    // `a;` can also be a part of the macro's own form, as in `[a; n]`.
    let in_statements = earlier
        .iter()
        .any(|statement| !matches!(statement, syn::Stmt::Expr(_, Some(_))));
    match last {
        syn::Stmt::Item(_) => true,
        // These have no value that could be called.
        syn::Stmt::Expr(Expr::While(_) | Expr::ForLoop(_), None) => true,
        syn::Stmt::Expr(Expr::If(choice), None) if choice.else_branch.is_none() => true,
        syn::Stmt::Expr(
            Expr::If(_) | Expr::Match(_) | Expr::Block(_) | Expr::Unsafe(_) | Expr::Loop(_),
            None,
        )
        | syn::Stmt::Macro(_) => in_statements,
        _ => false,
    }
}

/// Whether the `>` that ends `tokens` closes `::<..>`, the only generic arguments an
/// expression writes before a call's own. Any other is a comparison, a shift or `=>`.
fn ends_turbofish(tokens: &[TokenTree]) -> bool {
    let punct = |i: usize, c: char| matches!(&tokens[i], TokenTree::Punct(p) if p.as_char() == c);
    let mut open = 0;
    for i in (0..tokens.len()).rev() {
        let arrow = i > 0 && (punct(i - 1, '-') || punct(i - 1, '='));
        if punct(i, '>') && !arrow {
            open += 1;
        } else if punct(i, '>') && open == 0 {
            return false;
        } else if punct(i, '<') {
            open -= 1;
            if open == 0 {
                return i >= 2 && punct(i - 1, ':') && punct(i - 2, ':');
            }
        }
    }
    false
}

/// What a method of a standard container returns, where the guard follows it.
fn wrapped_method(wrapper: &str, args: &[Ty], name: &str) -> Ty {
    let inner = args.first().cloned().unwrap_or(Ty::Unknown);
    let option = |t: Ty| Ty::Wrap("Option".into(), vec![t]);
    let vec = |t: Ty| Ty::Wrap("Vec".into(), vec![t]);
    let value = args.get(1).cloned().unwrap_or(Ty::Unknown);
    match (wrapper, name) {
        (
            "Option" | "Result",
            "unwrap" | "expect" | "unwrap_or_default" | "unwrap_or" | "unwrap_or_else",
        ) => inner,
        (
            "Option" | "Result",
            "as_ref" | "as_mut" | "as_deref" | "as_deref_mut" | "clone" | "take" | "cloned"
            | "copied" | "or" | "or_else" | "filter" | "ok" | "by_ref",
        ) => option(inner),
        ("RefCell", "borrow" | "borrow_mut" | "get_mut" | "into_inner" | "take") => inner,
        ("Cell", "get" | "take" | "into_inner" | "get_mut") => inner,
        ("OnceCell" | "OnceLock", "get" | "get_mut") => option(inner),
        (
            "Vec" | "VecDeque",
            "last" | "first" | "last_mut" | "first_mut" | "pop" | "get" | "get_mut" | "pop_front"
            | "pop_back",
        ) => option(inner),
        (
            "Vec" | "HashSet" | "BTreeSet" | "VecDeque",
            "iter" | "iter_mut" | "into_iter" | "clone" | "as_slice" | "as_ref" | "to_vec"
            | "drain" | "as_mut" | "as_mut_slice",
        ) => vec(inner),
        ("HashMap" | "BTreeMap", "get" | "get_mut" | "remove") => option(value),
        ("HashMap" | "BTreeMap", "values" | "values_mut" | "into_values") => vec(value),
        _ => Ty::Unknown,
    }
}

/// The body of `matches!(expr, pattern if guard)`.
struct MatchesBody(Expr, Pat, Option<Expr>);

impl syn::parse::Parse for MatchesBody {
    fn parse(input: syn::parse::ParseStream) -> syn::Result<Self> {
        let e: Expr = input.parse()?;
        input.parse::<Token![,]>()?;
        let p = Pat::parse_multi_with_leading_vert(input)?;
        let g = if input.peek(Token![if]) {
            input.parse::<Token![if]>()?;
            Some(input.parse::<Expr>()?)
        } else {
            None
        };
        let _ = input.parse::<Option<Token![,]>>()?;
        if !input.is_empty() {
            return Err(input.error("rest"));
        }
        Ok(MatchesBody(e, p, g))
    }
}

impl<'ast> Visit<'ast> for Walker<'_, '_> {
    fn visit_expr(&mut self, e: &'ast Expr) {
        self.infer(e, false);
    }

    fn visit_path(&mut self, p: &'ast syn::Path) {
        self.record_path(&segments(p));
        visit::visit_path(self, p);
    }

    fn visit_pat(&mut self, p: &'ast Pat) {
        match p {
            Pat::Ident(pi) => {
                let name = pi.ident.to_string();
                if is_lower(&name) {
                    self.bind(name, Ty::Unknown);
                } else {
                    self.record_path(&[name]);
                }
                if let Some((_, sub)) = &pi.subpat {
                    self.visit_pat(sub);
                }
            }
            other => visit::visit_pat(self, other),
        }
    }

    fn visit_local(&mut self, l: &'ast syn::Local) {
        let mut ty = Ty::Unknown;
        if let Some(init) = &l.init {
            ty = self.infer(&init.expr, false);
            if let Some((_, d)) = &init.diverge {
                self.infer(d, false);
            }
        }
        self.bind_pat(&l.pat, ty);
    }

    /// A function written inside a block sees the module and the block's `use`, not the
    /// block's locals, and its parameters are its own.
    fn visit_item_fn(&mut self, f: &'ast syn::ItemFn) {
        if is_test_only(&f.attrs) {
            return;
        }
        self.note_nested(&f.sig, &f.block);
        self.walk_fn(&f.sig, &f.block);
    }

    /// An `impl` written inside a block: its methods are of the type it is for.
    fn visit_item_impl(&mut self, im: &'ast syn::ItemImpl) {
        if is_test_only(&im.attrs) {
            return;
        }
        let outer = self.self_ty;
        self.self_ty = match self
            .cx
            .ty_of(self.module, None, &self.overlays, &im.self_ty)
        {
            Ty::Def(d) => Some(d),
            _ => None,
        };
        self.impl_outside_methods(im);
        for item in &im.items {
            if let syn::ImplItem::Fn(f) = item
                && !is_test_only(&f.attrs)
            {
                self.note_nested(&f.sig, &f.block);
                self.walk_fn(&f.sig, &f.block);
            }
        }
        self.self_ty = outer;
    }

    fn visit_block(&mut self, b: &'ast syn::Block) {
        self.scopes.push(HashMap::new());
        let mut overlay = Scope::default();
        let mut has_use = false;
        for s in &b.stmts {
            if let syn::Stmt::Item(syn::Item::Use(u)) = s
                && !is_test_only(&u.attrs)
            {
                let mut names = Vec::new();
                super::model::use_tree(&u.tree, &mut Vec::new(), &mut names, &mut overlay.globs);
                overlay.imports.extend(names);
                has_use = true;
            }
        }
        if has_use {
            self.overlays.push(overlay);
        }
        self.macro_scopes.push(BTreeSet::new());
        for s in &b.stmts {
            if !stmt_is_test_only(s) {
                if let syn::Stmt::Item(syn::Item::Macro(im)) = s
                    && let Some(id) = &im.ident
                {
                    self.macro_scopes
                        .last_mut()
                        .expect("a macro scope")
                        .insert(id.to_string());
                }
                self.visit_stmt(s);
            }
        }
        self.macro_scopes.pop();
        if has_use {
            self.overlays.pop();
        }
        self.scopes.pop();
    }

    fn visit_macro(&mut self, m: &'ast syn::Macro) {
        let name = m
            .path
            .segments
            .last()
            .map(|s| s.ident.to_string())
            .unwrap_or_default();
        let def = self.record_macro_path(&segments(&m.path));
        if matches!(
            name.as_str(),
            "matches" | "assert_matches" | "debug_assert_matches"
        ) && let Ok(MatchesBody(e, p, g)) = m.parse_body::<MatchesBody>()
        {
            self.infer(&e, false);
            self.scopes.push(HashMap::new());
            self.visit_pat(&p);
            if let Some(g) = g {
                self.infer(&g, false);
            }
            self.scopes.pop();
            return;
        }
        if let Res::Def(d) = def
            && let Some(rule) = self.cx.macro_rules.get(&d)
            && self.visit_macro_rules_call(rule, &m.tokens)
        {
            return;
        }
        if let Ok(exprs) = m.parse_body_with(Punctuated::<Expr, Token![,]>::parse_terminated) {
            for e in &exprs {
                self.infer(e, false);
            }
            return;
        }
        self.scan_tokens(m.tokens.clone(), false);
    }
}

/// Whether a statement is under `#[cfg(test)]`.
fn stmt_is_test_only(s: &syn::Stmt) -> bool {
    match s {
        syn::Stmt::Local(l) => is_test_only(&l.attrs),
        syn::Stmt::Macro(m) => is_test_only(&m.attrs),
        syn::Stmt::Item(i) => is_test_only(item_attrs(i)),
        syn::Stmt::Expr(e, _) => is_test_only(expr_attrs(e)),
    }
}

/// The attributes of the statement-position expressions that can carry them.
fn expr_attrs(e: &Expr) -> &[syn::Attribute] {
    match e {
        Expr::Call(x) => &x.attrs,
        Expr::MethodCall(x) => &x.attrs,
        Expr::Assign(x) => &x.attrs,
        Expr::Macro(x) => &x.attrs,
        Expr::Block(x) => &x.attrs,
        Expr::If(x) => &x.attrs,
        Expr::Match(x) => &x.attrs,
        Expr::Unsafe(x) => &x.attrs,
        Expr::Binary(x) => &x.attrs,
        _ => &[],
    }
}
