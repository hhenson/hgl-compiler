//! The store as text, for goldens and for reading what the builder made.
//!
//! The compact view prints each file header, then each owner in source
//! order: its descriptor and roots, then its terms in ID order, which is
//! first-visit preorder with a parent's ID reserved before its
//! children's. A term's origin is inline, `Form@start..end/count`, with
//! byte offsets in the original file. A use whose origin is not the
//! term's own (a group, an expression statement) prints `via` that
//! origin. The full view adds every origin record, wrappers and
//! synthetic origins included.

use std::fmt::Write;

use super::BodyStore;
use super::origin::{Origin, TokenRole, TokenSite};
use super::owner::{FileHeader, OwnerBody, OwnerId, Slot};
use super::terms::{
    Aggregate, Arm, Binder, CollectionMode, Head, Input, IterationKind, Literal, Match, NameKey,
    Phase, Policy, Predicate, Primitive, ReadMode, ReturnScope, Role, StaticChoice, Term,
    TypeConstructor, Use,
};

/// How much the dump prints.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum View {
    /// Headers, descriptors, roots and terms.
    Compact,
    /// The compact view and every origin record.
    Full,
}

/// The whole store.
pub(crate) fn store(store: &BodyStore, view: View) -> String {
    let mut out = String::new();
    for (index, file) in store.files.iter().enumerate() {
        header(&mut out, index, file, view);
    }
    for index in 0..store.owners.len() {
        owner(&mut out, store, OwnerId(index as u32), view);
    }
    out
}

/// A token site: `"text"@start..end`.
fn site(token: &TokenSite) -> String {
    format!(
        "{:?}@{}..{}",
        &*token.text, token.span.start, token.span.end
    )
}

/// An origin inline: `Form@start..end/count`.
fn origin_text(origin: &Origin) -> String {
    format!(
        "{}@{}..{}/{}",
        origin.form.name(),
        origin.span.start,
        origin.span.end,
        origin.written_node_count
    )
}

/// The tokens the compact view prints on a term's line: the delimiters,
/// arrows and operators a rule may judge. Names, labels, keywords and
/// literals are printed with what they make.
fn shown(role: TokenRole) -> bool {
    matches!(
        role,
        TokenRole::Open
            | TokenRole::Close
            | TokenRole::Comma
            | TokenRole::Arrow
            | TokenRole::Operator
            | TokenRole::Ellipsis
            | TokenRole::Question
            | TokenRole::Qualifier
            | TokenRole::Unknown
    )
}

/// The printed tokens of an origin, each `role="text"@start..end`.
fn token_text(origin: &Origin, all: bool) -> String {
    origin
        .tokens
        .iter()
        .filter(|(role, _)| all || shown(*role))
        .map(|(role, token)| format!(" {}={}", role.name(), site(token)))
        .collect()
}

fn header(out: &mut String, index: usize, file: &FileHeader, view: View) {
    let root = &file.origins[file.root.index()];
    let _ = write!(out, "file {index} {}", origin_text(root));
    if let Some(module) = &file.module {
        let word = if module.application {
            "application"
        } else {
            "module"
        };
        let at = &file.origins[module.at.index()];
        let _ = write!(out, " {word} {} {}", path(&module.path), origin_text(at));
        if let Some(part) = &module.part {
            let _ = write!(out, " part={}", site(part));
        }
    }
    out.push('\n');
    for import in &file.imports {
        let at = &file.origins[import.at.index()];
        let _ = write!(out, "  use {} {}", path(&import.path), origin_text(at));
        if !import.names.is_empty() {
            let names: Vec<String> = import.names.iter().map(site).collect();
            let _ = write!(out, " names=[{}]", names.join(", "));
        }
        if let Some(alias) = &import.alias {
            let _ = write!(out, " alias={}", site(alias));
        }
        if import.omitted {
            out.push_str(" omitted");
        }
        out.push('\n');
    }
    let _ = writeln!(
        out,
        "  items=[{}] examples=[{}]",
        owners(&file.items),
        owners(&file.examples)
    );
    for (owner, target) in &file.example_targets {
        let _ = writeln!(
            out,
            "  example o{} position={} fence={}",
            owner.0, target.position, target.fence.start
        );
    }
    if view == View::Full {
        for (id, origin) in file.origins.iter().enumerate() {
            origin_line(out, id, origin);
        }
    }
}

fn owners(list: &[OwnerId]) -> String {
    list.iter()
        .map(|owner| format!("o{}", owner.0))
        .collect::<Vec<_>>()
        .join(", ")
}

fn path(words: &[TokenSite]) -> String {
    words
        .iter()
        .map(|word| &*word.text)
        .collect::<Vec<_>>()
        .join(".")
}

fn origin_line(out: &mut String, id: usize, origin: &Origin) {
    let _ = write!(
        out,
        "  #{id} {} order={}",
        origin_text(origin),
        origin.source_order
    );
    if let Some(scope) = origin.enclosing_scope {
        let _ = write!(out, " scope=#{}", scope.0);
    }
    if let Some(wrapped) = origin.wrapped {
        let _ = write!(out, " wrapped=#{}", wrapped.0);
    }
    if !origin.written {
        out.push_str(" synthetic");
    }
    out.push_str(&token_text(origin, true));
    out.push('\n');
}

/// One owner.
pub(crate) fn owner(out: &mut String, store: &BodyStore, id: OwnerId, view: View) {
    let body = &store.owners[id.index()];
    let file = &store.files[body.key.file as usize];
    let module = file
        .module
        .as_ref()
        .map_or_else(|| "?".to_string(), |module| path(&module.path));
    let declaration = &body.declaration;
    let name = declaration
        .name
        .as_ref()
        .map_or_else(|| "_".to_string(), |name| name.text.to_string());
    let _ = write!(
        out,
        "owner o{} {module}.{name} {} file={} {}",
        id.0,
        declaration.role.name(),
        body.key.file,
        origin_text(body.origin(body.at))
    );
    if let Some(name) = &declaration.name {
        let _ = write!(out, " name={}", site(name));
    }
    if let Some(parent) = body.key.parent {
        let _ = write!(out, " parent=o{}", parent.0);
    }
    if body.key.parent.is_some() || body.key.example {
        let _ = write!(out, " ordinal={}", body.key.ordinal);
    }
    for modifier in &declaration.modifiers {
        let _ = write!(out, " modifier={}", site(modifier));
    }
    if declaration.reference_result {
        out.push_str(" ref_result");
    }
    if declaration.omitted {
        out.push_str(" omitted");
    }
    out.push('\n');
    for annotation in &declaration.annotations {
        let _ = writeln!(
            out,
            "  annotation {}",
            origin_text(body.origin(*annotation))
        );
    }
    for (label, binders, policy) in [
        ("generic", &declaration.generics, None),
        (
            "config",
            &declaration.configuration,
            Some(Policy::Configuration),
        ),
        ("param", &declaration.parameters, Some(Policy::Parameter)),
        ("member", &declaration.members, None),
    ] {
        for (index, binder) in binders.iter().enumerate() {
            let _ = writeln!(
                out,
                "  {label}[{index}] {}",
                binder_text(body, binder, policy)
            );
        }
    }
    for entry in &declaration.recovered_configuration {
        let _ = write!(
            out,
            "  config recovered {}",
            origin_text(body.origin(entry.at))
        );
        if let Some((span, word)) = &entry.forbidden {
            let _ = write!(out, " forbidden={word:?}@{}..{}", span.start, span.end);
        }
        out.push('\n');
    }
    for clause in &declaration.properties {
        let _ = writeln!(
            out,
            "  properties {} domain={:?} members={:?}",
            origin_text(body.origin(clause.at)),
            clause.domain,
            clause.members
        );
    }
    let roots: Vec<String> = body
        .roots
        .iter()
        .filter(|(slot, _)| !slot.on_binder() || *slot == Slot::Recovered)
        .map(|(slot, root)| format!("{}={}", slot.name(), use_text(body, *root)))
        .collect();
    if !roots.is_empty() {
        let _ = writeln!(out, "  {}", roots.join(" "));
    }
    if !body.children.is_empty() {
        let _ = writeln!(out, "  children=[{}]", owners(&body.children));
    }
    for (index, term) in body.terms.iter().enumerate() {
        term_lines(out, body, index, term);
    }
    if view == View::Full {
        for (index, origin) in body.origins.iter().enumerate() {
            origin_line(out, index, origin);
        }
    }
}

/// A binder: its name, policy where the list does not imply it,
/// modifiers, type, default and cardinality.
fn binder_text(body: &OwnerBody, binder: &Binder, implied: Option<Policy>) -> String {
    let mut text = binder.name.as_ref().map_or_else(|| "_".to_string(), site);
    if Some(binder.policy) != implied {
        let _ = write!(text, " {}", binder.policy.name());
    }
    if binder.passing != super::terms::Passing::Ordinary {
        let _ = write!(text, " passing={:?}", binder.passing);
    }
    for modifier in &binder.modifiers {
        let _ = write!(text, " modifier={}", site(modifier));
    }
    if let Some(annotation) = binder.annotation {
        let _ = write!(text, " type={}", use_text(body, annotation));
    }
    if let Some(default) = binder.default {
        let _ = write!(text, " default={}", use_text(body, default));
    }
    if let Some(cardinality) = binder.cardinality {
        let _ = write!(
            text,
            " cardinality={}",
            origin_text(body.origin(cardinality))
        );
    }
    text
}

/// A use: `nK`, with `via Form@…` when written at another origin than
/// the term's own.
fn use_text(body: &OwnerBody, used: Use) -> String {
    if body.term_sites[used.term.index()] == used.at {
        format!("n{}", used.term.0)
    } else {
        format!("n{} via {}", used.term.0, origin_text(body.origin(used.at)))
    }
}

fn uses(body: &OwnerBody, list: &[Use]) -> String {
    list.iter()
        .map(|used| use_text(body, *used))
        .collect::<Vec<_>>()
        .join(", ")
}

fn term_lines(out: &mut String, body: &OwnerBody, index: usize, term: &Term) {
    let at = body.origin(body.term_sites[index]);
    let place = format!("{}{}", origin_text(at), token_text(at, false));
    let _ = write!(out, "n{index} ");
    match term {
        Term::Atom(literal) => {
            let _ = writeln!(out, "Atom {} {place}", literal_text(literal));
        }
        Term::Ref(key) => {
            let _ = writeln!(out, "Ref {} {place}", key_text(key));
        }
        Term::Apply { head, inputs } => {
            let _ = write!(out, "Apply {} {place}", head_text(body, head));
            if let Head::Primitive(Primitive::Type(TypeConstructor::Function(phase))) = head {
                let mode = match phase {
                    Phase::Value => "const",
                    Phase::Temporal => "temporal",
                };
                let _ = write!(out, " mode={mode}");
            }
            out.push('\n');
            if !inputs.is_empty() {
                let inputs: Vec<String> =
                    inputs.iter().map(|input| input_text(body, input)).collect();
                let _ = writeln!(out, "  {}", inputs.join("   "));
            }
        }
        Term::Region { steps, tail } => {
            let _ = write!(out, "Region {place} steps=[{}]", uses(body, steps));
            if let Some(tail) = tail {
                let _ = write!(out, " tail={}", use_text(body, *tail));
            }
            out.push('\n');
        }
        Term::Bind { binder } => {
            let _ = writeln!(out, "Bind {} {place}", binder_text(body, binder, None));
        }
        Term::Lambda {
            params,
            result,
            body: lambda,
        } => {
            let _ = write!(out, "Lambda {place}");
            if let Some(result) = result {
                let _ = write!(out, " result={}", use_text(body, *result));
            }
            let _ = writeln!(out, " body={}", use_text(body, *lambda));
            for (index, param) in params.iter().enumerate() {
                let _ = writeln!(
                    out,
                    "  param[{index}] {}",
                    binder_text(body, param, Some(Policy::Lambda))
                );
            }
        }
        Term::Select { subject, arms } => {
            let _ = write!(out, "Select {place}");
            if let Some(subject) = subject {
                let _ = write!(out, " subject={}", use_text(body, *subject));
            }
            out.push('\n');
            for arm in arms {
                let _ = writeln!(out, "  {}", arm_text(body, arm));
            }
        }
        Term::Iterate {
            kind,
            domain,
            binders,
            body: iterated,
            collect,
        } => {
            let kind = match kind {
                IterationKind::Each => "each",
                IterationKind::While => "while",
            };
            let binders: Vec<String> = binders
                .iter()
                .map(|binder| binder.name.as_ref().map_or_else(|| "_".to_string(), site))
                .collect();
            let _ = writeln!(
                out,
                "Iterate {kind} {place} domain={} binders=[{}] body={} collect={}",
                use_text(body, *domain),
                binders.join(", "),
                use_text(body, *iterated),
                collection_text(*collect)
            );
        }
        Term::Leave { target, value } => {
            let target = match target {
                ReturnScope::Owner => "owner".to_string(),
                ReturnScope::Lambda(lambda) => format!("lambda(n{})", lambda.0),
            };
            let _ = write!(out, "Leave {target} {place}");
            if let Some(value) = value {
                let _ = write!(out, " value={}", use_text(body, *value));
            }
            out.push('\n');
        }
        Term::Gap { surviving } => {
            let _ = writeln!(out, "Gap {place} surviving=[{}]", uses(body, surviving));
        }
    }
}

fn literal_text(literal: &Literal) -> String {
    match literal {
        Literal::Integer(text) => format!("integer({text:?})"),
        Literal::Float(text) => format!("float({text:?})"),
        Literal::String(text) => format!("string({text:?})"),
        Literal::Bool(value) => format!("bool({value})"),
        Literal::Null => "null".to_string(),
        Literal::Duration(text) => format!("duration({text:?})"),
        Literal::Tenor(text) => format!("tenor({text:?})"),
        Literal::Temporal(text) => format!("temporal({text:?})"),
        Literal::Member(text) => format!("member({text:?})"),
        Literal::KeyPart(text, _) => format!("key_part({text:?})"),
        Literal::Absent => "absent".to_string(),
        Literal::Unbounded => "unbounded".to_string(),
        Literal::Category(text) => format!("category({text:?})"),
    }
}

fn key_text(key: &NameKey) -> String {
    match key {
        NameKey::Builtin(word) => format!("builtin({word})"),
        NameKey::Lexical(path) => format!(
            "lexical({})",
            path.iter()
                .filter(|word| !word.is_qualifier())
                .map(|word| &*word.text)
                .collect::<Vec<_>>()
                .join("::")
        ),
    }
}

fn head_text(body: &OwnerBody, head: &Head) -> String {
    match head {
        Head::Callable(callee) => format!("callable({})", use_text(body, *callee)),
        Head::Identity(name) => format!("identity({name})"),
        Head::Primitive(primitive) => primitive_text(*primitive),
    }
}

fn primitive_text(primitive: Primitive) -> String {
    match primitive {
        Primitive::Aggregate(aggregate) => format!(
            "aggregate({})",
            match aggregate {
                Aggregate::Product => "product",
                Aggregate::Sequence => "sequence",
                Aggregate::Braces => "braces",
            }
        ),
        Primitive::Type(constructor) => format!(
            "type({})",
            match constructor {
                TypeConstructor::Tuple => "Tuple",
                TypeConstructor::List => "List",
                TypeConstructor::Set => "Set",
                TypeConstructor::Dict => "Dict",
                TypeConstructor::RollingWindow => "RollingWindow",
                TypeConstructor::Endpoint => "Endpoint",
                TypeConstructor::Atomic => "Atomic",
                TypeConstructor::Result => "Result",
                TypeConstructor::Delta => "Delta",
                TypeConstructor::Nullable => "Nullable",
                TypeConstructor::Keyed => "Keyed",
                TypeConstructor::StripNull => "StripNull",
                TypeConstructor::PackMember => "PackMember",
                TypeConstructor::Pack => "Pack",
                TypeConstructor::Function(_) => "Function",
            }
        ),
        Primitive::Entries => "entries".to_string(),
        Primitive::Specialize => "specialize".to_string(),
        Primitive::TypeQuery => "type_query".to_string(),
        Primitive::Predicate(predicate) => format!(
            "predicate({})",
            match predicate {
                Predicate::And => "and",
                Predicate::Or => "or",
                Predicate::Not => "not",
                Predicate::Membership => "membership",
                Predicate::Is => "is",
                Predicate::Cast => "as",
                Predicate::Equal => "equal",
                Predicate::NotEqual => "not_equal",
                Predicate::Call => "call",
            }
        ),
        Primitive::Range => "range".to_string(),
        Primitive::Store => "store".to_string(),
        Primitive::Capability => "capability".to_string(),
        Primitive::Hook(hook) => format!("hook({})", format!("{hook:?}").to_lowercase()),
        Primitive::Yield => "yield".to_string(),
        Primitive::Assert => "assert".to_string(),
        Primitive::Raises => "raises".to_string(),
        Primitive::Eval => "eval".to_string(),
        Primitive::Run => "run".to_string(),
        Primitive::Instantiate => "instantiate".to_string(),
        Primitive::Bind => "bind".to_string(),
    }
}

fn input_text(body: &OwnerBody, input: &Input) -> String {
    let (role, argument) = match &input.role {
        Role::Positional => ("positional".to_string(), true),
        Role::Labelled(label) => (format!("labelled {}", site(label)), true),
        Role::Configuration(label) => (format!("config {}", site(label)), true),
        Role::Spread => ("spread".to_string(), true),
        Role::Generic => ("generic".to_string(), false),
        Role::Binder => ("binder".to_string(), false),
        Role::Param(label, bound) => {
            let mut text = "param".to_string();
            if let Some(label) = label {
                text.push_str(&format!(" {}", site(label)));
            }
            if let Some(bound) = bound {
                text.push_str(&format!(
                    " cardinality={}",
                    origin_text(body.origin(*bound))
                ));
            }
            (text, false)
        }
        Role::Operand(slot) => (slot.name().to_string(), false),
    };
    let mode = match input.mode {
        ReadMode::Place => ":place",
        ReadMode::Cold => ":cold",
        ReadMode::Conditional => ":conditional",
        ReadMode::Value | ReadMode::Type => "",
    };
    let mut text = format!("{role}{mode} -> {}", use_text(body, input.value));
    if argument && input.at != input.value.at {
        let _ = write!(text, " {}", origin_text(body.origin(input.at)));
    }
    text
}

fn arm_text(body: &OwnerBody, arm: &Arm) -> String {
    let test = match &arm.test {
        Match::Boolean(condition) => format!("boolean({})", use_text(body, *condition)),
        Match::Label(label) => format!("label({})", use_text(body, *label)),
        Match::Default => "default".to_string(),
        Match::Static(StaticChoice::Constructor { guard, .. }) => {
            format!("static(constructor {})", use_text(body, *guard))
        }
        Match::Static(StaticChoice::Comparison) => "static(comparison)".to_string(),
    };
    let mut text = format!("{test} -> {}", use_text(body, arm.body));
    if arm.at != arm.body.at {
        let _ = write!(text, " {}", origin_text(body.origin(arm.at)));
    }
    text
}

fn collection_text(collect: CollectionMode) -> &'static str {
    match collect {
        CollectionMode::Nothing => "nothing",
        CollectionMode::List => "list",
        CollectionMode::Pack => "pack",
        CollectionMode::All => "all",
        CollectionMode::Any => "any",
    }
}
