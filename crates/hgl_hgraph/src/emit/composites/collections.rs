//! Writes set and dictionary literals, indexing, assignment and iteration.

use hgl_analyser::Type;
use hgl_analyser::hir::{Expr, ExprKind, LocalId};
use hgl_diagnostics::Location;

use crate::emit::Emitter;
use crate::emit::calls::changes;
use crate::emit::expressions::reads_an_element;
use crate::emit::names;
use crate::emit::reasons;
use crate::emit::statements::Scope;
use crate::runtime;

impl Emitter<'_> {
    /// `[a, b]` where a set is expected (EXPR-9), and `[]` where a set or
    /// a dictionary is: each entry evaluated in the order written.
    pub(in crate::emit) fn set_literal(
        &mut self,
        scope: &mut Scope,
        value: &Expr,
        entries: &[Expr],
    ) -> String {
        let Some(ty) = self.written_type(&value.ty, value.at) else {
            return "0".to_string();
        };
        match &value.ty {
            // A lifted call of `make_set_` (EXPR-33, COLL-7) gives this too:
            // its node publishes the change from the set it gave before.
            Type::Set(element) => {
                if !entries
                    .iter()
                    .all(|entry| self.check_any_conversion(element, entry))
                {
                    return "0".to_string();
                }
                self.constructed(scope, &ty, entries)
            }
            Type::Dict { .. } if entries.is_empty() => format!("{ty}{{}}"),
            _ => self.missing_reason(value.at, reasons::with(&reasons::VALUE_TYPE, &[&value.ty])),
        }
    }

    /// `[key: value, ...]` where a dictionary is expected (EXPR-9): each
    /// key and each value evaluated in the order written. Where an entry
    /// after the first runs statements, which may change what an earlier
    /// one read, each is first held as a value of its own. Where the
    /// compiler does not see that two keys are one, the value written last
    /// is the one held (EXPR-9), which `dict_of` keeps. The node of a lifted
    /// `make_dict_` calls a function whose result this is (EXPR-33, COLL-7).
    pub(in crate::emit) fn dict_literal(
        &mut self,
        scope: &mut Scope,
        value: &Expr,
        entries: &[(Expr, Expr)],
    ) -> String {
        let Type::Dict { key, value: held } = &value.ty else {
            return self
                .missing_reason(value.at, reasons::with(&reasons::VALUE_TYPE, &[&value.ty]));
        };
        let (Some(key_type), Some(value_type)) = (
            self.written_type(key, value.at),
            self.written_type(held, value.at),
        ) else {
            return "0".to_string();
        };
        if !entries
            .iter()
            .all(|(k, v)| self.check_any_conversion(key, k) && self.check_any_conversion(held, v))
        {
            return "0".to_string();
        }
        if entries.is_empty() {
            return format!(
                "::{}::dict<{key_type}, {value_type}>{{}}",
                runtime::NAMESPACE
            );
        }
        let made = format!(
            "::{}::dict_of<{key_type}, {value_type}>",
            runtime::NAMESPACE
        );
        let flattened: Vec<&Expr> = entries
            .iter()
            .flat_map(|(key, value)| [key, value])
            .collect();
        let ordered = flattened.iter().skip(1).any(|entry| changes(entry));
        if !ordered {
            let pairs: Vec<String> = entries
                .iter()
                .map(|(key, value)| {
                    let key = self.expression(scope, key);
                    let value = self.expression(scope, value);
                    format!("{{{key}, {value}}}")
                })
                .collect();
            return format!("{made}({{{}}})", pairs.join(", "));
        }
        let mut steps = String::new();
        let mut pairs = Vec::new();
        for (key, held) in entries {
            let key = self.expression(scope, key);
            let held = self.expression(scope, held);
            let key_name = names::temporary("key", self.temporary());
            let value_name = names::temporary("value", self.temporary());
            steps.push_str(&format!(
                "const {key_type} {key_name} = {key}; const {value_type} {value_name} = {held}; "
            ));
            pairs.push(format!("{{{key_name}, {value_name}}}"));
        }
        scope.acted = true;
        let Some(ty) = self.written_type(&value.ty, value.at) else {
            return "0".to_string();
        };
        format!(
            "[&]() -> {ty} {{ {steps}return {made}({{{}}}); }}()",
            pairs.join(", ")
        )
    }

    /// `book[key]` of a dictionary (ERR-6, EXPR-7): "brackets and `at`
    /// are strict point-in-time reads; absence fails", with
    /// `value.missing_key`. The dictionary, then the key (EXPR-2): where
    /// they are held (`expressions::held_read`), the dictionary is held
    /// first and the value read is a value of its own.
    pub(in crate::emit) fn dict_read(
        &mut self,
        scope: &mut Scope,
        value: &Expr,
        base: &Expr,
        index: &Expr,
    ) -> String {
        if let Type::Dict { key, .. } = &base.ty
            && !self.check_any_conversion(key, index)
        {
            return "0".to_string();
        }
        if self.held_read(base, index) {
            let Some(ty) = self.written_type(&value.ty, value.at) else {
                return "0".to_string();
            };
            let (Some(book_type), Some(key_type)) = (
                self.written_type(&base.ty, base.at),
                self.written_type(&index.ty, index.at),
            ) else {
                return "0".to_string();
            };
            let held = if self.refers(base) && !changes(index) {
                format!("const {book_type}&")
            } else {
                format!("const {book_type}")
            };
            let base = self.expression(scope, base);
            let index = self.expression(scope, index);
            scope.acted = true;
            let book = names::temporary("book", self.temporary());
            let key = names::temporary("key", self.temporary());
            return format!(
                "[&]() -> {ty} {{ {held} {book} = {base}; const {key_type} {key} = {index}; return ::{}::entry_at({book}, {key}); }}()",
                runtime::NAMESPACE
            );
        }
        let base = self.expression(scope, base);
        let index = self.expression(scope, index);
        scope.acted = true;
        format!("::{}::entry_at({base}, {index})", runtime::NAMESPACE)
    }

    /// `book[key]` as a place (EXPR-3): "A key the dictionary has not is
    /// added" where `adds`, the place the assignment writes whole;
    /// otherwise the key must be there, as a compound assignment reads
    /// the place first. `base` is the dictionary's place, `listed` it
    /// written. EXPR-2: the dictionary's place, then the key. Where the
    /// key is held before the statement (`holds`), a dictionary's place
    /// that is read checked (an element or an entry) is checked there
    /// first; where it is not, and both that place and the key may fail,
    /// the entry is made by a lambda that takes them in that order, as a
    /// list's element is (`statements::place_held`).
    pub(in crate::emit) fn dict_place(
        &mut self,
        scope: &mut Scope,
        (base, listed): (&Expr, String),
        index: &Expr,
        holds: bool,
        adds: bool,
    ) -> Option<String> {
        if let Type::Dict { key, .. } = &base.ty
            && !self.check_any_conversion(key, index)
        {
            return None;
        }
        let function = format!(
            "::{}::{}",
            runtime::NAMESPACE,
            if adds { "entry" } else { "entry_at" }
        );
        let held = holds
            && !matches!(
                index.kind,
                ExprKind::Literal(_) | ExprKind::EnumMember { .. }
            );
        if held && reads_an_element(base) {
            scope.before.push(format!("static_cast<void>({listed});"));
        }
        let written = self.expression(scope, index);
        let key_type = self.named_type(&index.ty)?;
        if held {
            let key = names::temporary("key", self.temporary());
            scope
                .before
                .push(format!("const {key_type} {key} = {written};"));
            return Some(format!("{function}({listed}, {key})"));
        }
        if !holds && reads_an_element(base) && self.may_fail_here(index) {
            // A reference to the entry, or the place that adds it, which
            // holds its dictionary by reference and its key as a value.
            let result = match &base.ty {
                _ if adds => String::new(),
                Type::Dict { value, .. } => format!(" -> {}&", self.named_type(value)?),
                _ => return None,
            };
            let book = names::temporary("book", self.temporary());
            let key = names::temporary("key", self.temporary());
            return Some(format!(
                "[&](){result} {{ auto& {book} = {listed}; const {key_type} {key} = {written}; return {function}({book}, {key}); }}()"
            ));
        }
        Some(format!("{function}({listed}, {written})"))
    }

    /// CTRL-12: bind a list or set member, or a dictionary entry, for one
    /// pass. Hold the collection where it could change or outlive its source.
    pub(in crate::emit) fn collection_header(
        &mut self,
        scope: &mut Scope,
        bound: &[LocalId],
        sequence: &Expr,
        at: Location,
        indent: &str,
    ) -> Option<String> {
        let names: Vec<_> = bound.iter().map(|&local| scope.local(local)).collect();
        let copied = bound.iter().any(|local| scope.copies.copied(*local));
        let (whole, binding) = match (&sequence.ty, names.as_slice()) {
            (Type::List { element, .. }, [name]) => {
                let element = self.written_type(element, at)?;
                let reference = if copied { "" } else { "&" };
                (
                    self.written_type(&sequence.ty, at)?,
                    format!("const {element}{reference} {name}"),
                )
            }
            (Type::Set(element), [name]) => {
                let whole = self.written_type(&sequence.ty, at)?;
                let element = self.written_type(element, at)?;
                (whole, format!("[[maybe_unused]] const {element}& {name}"))
            }
            (Type::Dict { .. }, [key, value]) => (
                self.written_type(&sequence.ty, at)?,
                format!("[[maybe_unused]] const auto& [{key}, {value}]"),
            ),
            _ => {
                self.refuse(at, &reasons::VALUE_FOR);
                return None;
            }
        };
        let items = self.expression(scope, sequence);
        // Keep the snapshot with the loop header. Source directives inside
        // a multiline collection expression already have their own indentation.
        let (setup, over) = if copied || !self.refers(sequence) {
            let held = names::temporary("items", self.temporary());
            (format!("const {whole} {held} = {items};\n{indent}"), held)
        } else {
            (String::new(), items)
        };
        Some(format!("{setup}for ({binding} : {over})\n{indent}{{"))
    }
}
