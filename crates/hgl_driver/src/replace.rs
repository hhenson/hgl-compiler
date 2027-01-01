//! What `hgl run` replaces in an application before it runs it, and
//! the configuration it supplies the application's run.
//!
//! RUN-2: "What starts an application supplies its run's configuration
//! (RUN-6), and may replace an argument of its entry with a constant
//! checked against the type it replaces: what the application writes is
//! the default. It does not change the word of the run statement."
//! RUN-6: "the application gives the fields that leaves out their
//! defaults, `inject run_config{length: 3s}` ... An `end` or a `length`
//! that what starts an application gives replaces a default of either."
//!
//! `--arg upto=5` replaces an argument of the entry, and `--config
//! length=10s` supplies a field of the configuration: `start`, `end` or
//! `length`, core's `RunConfig`'s. The value is HGL, one expression. An
//! argument is put in the text of the application's run statement, in
//! place of what the application wrote there or beside it. A field is
//! put in the braces of the application's `inject run_config`, in place
//! of the default it gives the field, beside the others, or in braces
//! of its own; an `end` takes out a default `length` and a `length` a
//! default `end`. Where the application injects no `run_config`, one is
//! written before its run statement. The program is then read and
//! checked again as if the application had written it, so a value is
//! held to every rule one written in the application is: its type, that
//! it is value code, and the names it may use. `run_config` then reads
//! the configuration as supplied.
//!
//! ```text
//! inject run_config{length: 3s}                the application
//! eval counted(upto: 3)
//! --arg upto=5 --config end=@2026-01-02T00:00:00Z
//! inject run_config{end: (@2026-01-02T00:00:00Z)}
//! eval counted(upto: (5))
//! ```

use hgl_analyser::hir::{Argument, ExprKind};
use hgl_analyser::written::WrittenView;
use hgl_analyser::{
    Argument as GenericArgument, Detail, GenericKind, ImportKind, ParsedFile, Program, RUN_CONFIG,
    Signature, Type,
};
use hgl_diagnostics::Diagnostics;
use hgl_lexer::{lex, literal};
use hgl_parser::{Entry, HasSpan, Limits, SyntaxKind, SyntaxNode};
use hgl_source::{FileId, SourceMap, Span};

/// One replacement, as the command line gives it: `upto=5`.
#[derive(Debug, Clone)]
pub struct Replacement {
    /// The parameter of the entry, or the field of the configuration.
    pub name: String,
    /// What to give it: HGL, one expression.
    pub value: String,
}

/// Application inputs supplied on the command line (RUN-2, RUN-6).
pub struct Replacements<'a> {
    /// The application selected by path, when named.
    pub application: Option<&'a str>,
    /// Entry arguments to replace.
    pub arguments: &'a [Replacement],
    /// Run configuration fields to supply.
    pub configuration: &'a [Replacement],
}

/// Reads `NAME=VALUE`. The command line's parser calls this for each
/// `--arg` and each `--config`, and prints the message of a failure.
pub fn replacement(written: &str) -> Result<Replacement, String> {
    // The first `=` ends the name: a value may hold one, `a == b`.
    let Some((name, value)) = written.split_once('=') else {
        return Err("a replacement is NAME=VALUE".to_string());
    };
    let (name, value) = (name.trim(), value.trim());
    let named = !name.is_empty()
        && name
            .chars()
            .all(|character| character.is_alphanumeric() || character == '_');
    if !named {
        return Err(format!("`{name}` is no name of a parameter or a field"));
    }
    if value.is_empty() {
        return Err(format!("`{name}` is given no value"));
    }
    Ok(Replacement {
        name: name.to_string(),
        value: value.to_string(),
    })
}

/// Checks that `value` is one HGL expression on one line with no
/// comment: text that can stand between parentheses where an argument
/// is written and be that argument and nothing more.
///
/// What is read is the value as it is put in the run statement,
/// between its parentheses: there `.buy`, a member of the enum the
/// place expects (TYPE-7), is an expression, which it is not where a
/// statement begins.
fn one_expression(replacement: &Replacement, limits: Limits) -> Result<(), String> {
    let Replacement { name, value } = replacement;
    let mut sources = SourceMap::new();
    let file = sources
        .add(format!("the value of `{name}`"), format!("({value})"))
        .map_err(|error| error.to_string())?;
    let mut diagnostics = Diagnostics::new();
    let tokens = lex(&sources, file, &mut diagnostics);
    literal::validate_literals(&sources, file, &tokens, &mut diagnostics);
    let parse = hgl_parser::parse(
        &sources,
        file,
        &tokens,
        Entry::Statements,
        limits,
        &mut diagnostics,
    );
    if let Some(first) = diagnostics.as_slice().first() {
        return Err(format!(
            "the value of `{name}`, `{value}`, is not one HGL expression: {}",
            first.message
        ));
    }
    let root = parse.syntax();
    let statements: Vec<SyntaxNode> = root.children().collect();
    // The statement is the parentheses and what they hold, and no
    // more: `3) + (4` between them is a sum of two, and `3, 4` a tuple
    // (written `(3, 4)`, it is one value, a tuple).
    let expression = match statements.as_slice() {
        [statement] if statement.kind() == SyntaxKind::ExprStmt => {
            let parts: Vec<SyntaxNode> = statement.children().collect();
            parts.len() == 1 && parts[0].kind() == SyntaxKind::ParenExpr
        }
        _ => false,
    };
    // A line comment would take the rest of the line the value is put
    // on, and a line break could end a statement there.
    let one_line = root
        .descendants_with_tokens()
        .filter_map(|element| element.into_token())
        .all(|token| {
            !matches!(
                token.kind(),
                SyntaxKind::Newline
                    | SyntaxKind::LineContinuation
                    | SyntaxKind::LineComment
                    | SyntaxKind::BlockComment
                    | SyntaxKind::DocComment
            )
        });
    if !expression || !one_line {
        return Err(format!(
            "the value of `{name}`, `{value}`, is not one HGL expression"
        ));
    }
    Ok(())
}

/// What stands before an argument added at the `)` at `close`: nothing
/// after the `(` of an empty list or after a trailing comma, and a
/// comma otherwise.
fn separator(
    root: &SyntaxNode,
    close: u32,
    changes: &[(Span, String)],
) -> Result<&'static str, String> {
    let unread = || "the run statement could not be read for a replacement".to_string();
    let token = root
        .token_at_offset(close.into())
        .right_biased()
        .filter(|token| token.kind() == SyntaxKind::RParen)
        .ok_or_else(unread)?;
    let mut before = token.prev_token();
    while let Some(token) = &before {
        // RUN-2, GEN-8c, GEN-8d: moving named values into the generic prefix
        // can leave no argument before the one we are adding.
        let removed = changes.iter().any(|(span, text)| {
            text.is_empty() && (span.start..span.end).contains(&token.span().start)
        });
        if !token.kind().is_trivia() && !removed {
            break;
        }
        before = token.prev_token();
    }
    match before.ok_or_else(unread)?.kind() {
        SyntaxKind::LParen | SyntaxKind::Comma => Ok(""),
        _ => Ok(", "),
    }
}

/// The list of arguments of the run statement that replacements are
/// made in: the entry's call.
struct Written<'a> {
    /// What takes the arguments, to say in a message: "the entry
    /// `counted`".
    owner: String,
    /// What one of its names is: "parameter" or "field".
    what: &'static str,
    /// The names it has, in order: an [`Argument::parameter`] is a
    /// position among them.
    names: Vec<&'a str>,
    /// The arguments the application wrote.
    given: &'a [Argument],
    /// Where the `)` that ends the list is.
    close: u32,
}

impl Written<'_> {
    /// The place of `name` among the names, or the message that says
    /// there is none.
    fn place(&self, name: &str) -> Result<usize, String> {
        self.names
            .iter()
            .position(|known| *known == name)
            .ok_or_else(|| {
                let has = if self.names.is_empty() {
                    "none".to_string()
                } else {
                    self.names.join(", ")
                };
                format!("{} has no {} `{name}`: it has {has}", self.owner, self.what)
            })
    }

    /// The changes of text that make `replacements` in this list: the
    /// value of an argument the application wrote is replaced, and one
    /// it left out is added by name at the end.
    fn changes(
        &self,
        root: &SyntaxNode,
        replacements: &[Replacement],
        changes: &mut Vec<(Span, String)>,
    ) -> Result<(), String> {
        let mut added = Vec::new();
        for Replacement { name, value } in replacements {
            let place = self.place(name)?;
            let written = self
                .given
                .iter()
                .find(|argument| argument.parameter == Some(place));
            match written {
                Some(argument) => changes.push((argument.value.at.span, format!("({value})"))),
                None => added.push(format!("{name}: ({value})")),
            }
        }
        if !added.is_empty() {
            let separator = separator(root, self.close, changes)?;
            changes.push((
                Span::empty(self.close),
                format!("{separator}{}", added.join(", ")),
            ));
        }
        Ok(())
    }
}

/// What an application runs: the entry its run statement calls, and
/// the generic arguments the call comes to.
///
/// RUN-2: a replacement is "a constant checked against the type it
/// replaces". The types of an entry's parameters are fixed by which
/// function the entry is and by its generic arguments, so a
/// replacement that leaves this as it was is checked against those
/// types, and one that changes it, `"text"` where `echo(value: 3)`
/// made `T` an `i64`, is of another type than it replaces.
///
/// Two are equal where they are one declaration with the same generic
/// arguments, each a type by its own declaration and not by its name:
/// two modules may each have a `Side`. The program is read twice from
/// the same files in the same order, so a declaration has one place in
/// both readings.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct EntryCall {
    /// The position of the entry's module in `Program::modules`.
    module: usize,
    /// The position of the entry in that module's declarations. Two
    /// candidates of one operator have one name, and two places.
    declaration: usize,
    /// The generic arguments the call comes to.
    generics: Vec<GenericArgument>,
}

impl EntryCall {
    /// The call of the application `path` of `program`. `None` where
    /// the program has no such application, or its run statement calls
    /// no function.
    pub(crate) fn of(program: &Program, path: &str) -> Option<EntryCall> {
        let run = program
            .modules
            .iter()
            .find(|module| module.path == path)?
            .run_body
            .as_ref()?;
        let ExprKind::Call { callee, .. } = &run.call.kind else {
            return None;
        };
        let (module, declaration) = callee.declaration()?;
        Some(EntryCall {
            module,
            declaration,
            generics: callee.generics().to_vec(),
        })
    }

    /// The entry as a message names it: `demo.sides::echo<i64>`. Two
    /// that are not equal may be named alike, where their generic
    /// arguments are types of one name.
    pub(crate) fn shown(&self, program: &Program) -> String {
        let declared = &program.modules[self.module];
        let written: Vec<String> = self
            .generics
            .iter()
            .map(|given| given.to_string())
            .collect();
        let generics = if written.is_empty() {
            String::new()
        } else {
            format!("<{}>", written.join(", "))
        };
        format!(
            "{}::{}{generics}",
            declared.path, declared.declarations[self.declaration].name
        )
    }
}

/// GEN-8c: a label on the call itself can supply a generic value. A label
/// inside a nested call belongs to that other call.
fn named_slot(argument: &SyntaxNode, signature: &Signature) -> Option<usize> {
    let mut tokens = argument
        .children_with_tokens()
        .filter(|item| !item.kind().is_trivia());
    let name = tokens.next()?.into_token()?;
    if tokens.next()?.kind() != SyntaxKind::Colon {
        return None;
    }
    signature.generics.iter().position(|generic| {
        matches!(generic.kind, GenericKind::Value(_)) && generic.name == name.text()
    })
}

/// GEN-8c: keep trailing named values in place. A named value before
/// an inferred type must move into the positional prefix to reach that
/// type. Remove its original entry and one separator, preserving the
/// spans of ordinary arguments for the replacement pass.
fn generic_prefix(
    call: &SyntaxNode,
    signature: &Signature,
    count: usize,
    edits: &mut Vec<(Span, String)>,
) -> usize {
    let lists = || {
        call.children().filter(|list| {
            matches!(
                list.kind(),
                SyntaxKind::ArgList | SyntaxKind::OperatorConfig
            )
        })
    };
    let mut named = vec![false; count];
    for argument in lists().flat_map(|list| list.children()) {
        if let Some(slot) = named_slot(&argument, signature).and_then(|index| named.get_mut(index))
        {
            *slot = true;
        }
    }
    let end = named
        .iter()
        .rposition(|given| !given)
        .map_or(0, |last| last + 1);
    if !named[..end].contains(&true) {
        return end;
    }
    for list in lists() {
        let moved = |arg: &SyntaxNode| named_slot(arg, signature).is_some_and(|slot| slot < end);
        let mut arguments = list.children();
        let Some(first) = arguments.find(|arg| !moved(arg)) else {
            let span = list.span();
            // EXPR-10: empty configuration braces are invalid.
            let remove = if list.kind() == SyntaxKind::OperatorConfig {
                span
            } else {
                Span::new(span.start + 1, span.end - 1)
            };
            edits.push((remove, String::new()));
            continue;
        };
        if let Some(start) = list.first_child().filter(|arg| *arg != first) {
            edits.push((
                Span::new(start.span().start, first.span().start),
                String::new(),
            ));
        }
        let mut previous = first.span().end;
        for arg in arguments {
            if moved(&arg) {
                edits.push((Span::new(previous, arg.span().end), String::new()));
            }
            previous = arg.span().end;
        }
    }
    end
}

/// Edits that make inferred generic arguments explicit in the entry call,
/// such as inserting `<i64>` in `echo(value: 3)`. `None` where the call infers
/// none: the entry has no generic parameter, or the application wrote
/// its arguments.
///
/// A replacement is read in place of an argument, and the entry's
/// generic arguments may have been inferred from that argument. With
/// them written the replacement is read as the argument was expected:
/// `.sell` is a member of the `Side` the call made `T`, and `3` the
/// `f64` it made it (EXPR-5).
///
/// Named types use the application's imports (UNIT-2). The caller checks
/// that the application reads as it did with the text written, before
/// relying on a spelling that may be unavailable or shadowed.
pub(crate) fn inferred_generics(
    files: &[ParsedFile],
    program: &Program,
    path: &str,
) -> Option<Vec<(Span, String)>> {
    let application = program.modules.iter().find(|module| module.path == path)?;
    let run = application.run_body.as_ref()?;
    let imports = &application
        .files
        .iter()
        .find(|file| file.file == run.call.at.file)?
        .imports;
    let entry = EntryCall::of(program, path)?;
    if entry.generics.is_empty() {
        return None;
    }
    let root = &files
        .iter()
        .find(|parsed| parsed.file == run.call.at.file)?
        .root;
    // RUN-2, GEN-8.2: a typed call can still infer a suffix. Insert it
    // after the last written argument, ahead of any trailing comma.
    let call = root.descendants().find(|node| {
        let range = node.text_range();
        matches!(
            node.kind(),
            SyntaxKind::CallExpr | SyntaxKind::TypedConstructor
        ) && u32::from(range.start()) == run.call.at.span.start
            && u32::from(range.end()) == run.call.at.span.end
    })?;
    let (after, supplied) = if call.kind() == SyntaxKind::TypedConstructor {
        let args = call
            .children()
            .find(|node| node.kind() == SyntaxKind::GenericArgs)?;
        (args.last_child()?, args.children().count())
    } else {
        let name = call
            .children()
            .find(|node| node.kind() == SyntaxKind::NameExpr)?;
        (name, 0)
    };
    let Detail::Callable(signature) = program.modules[entry.module]
        .details
        .get(entry.declaration)?
    else {
        return None;
    };
    let mut edits = Vec::new();
    let end = generic_prefix(&call, signature, entry.generics.len(), &mut edits);
    if supplied >= end {
        return None;
    }
    let alias = |module, name: &str| {
        if imports.iter().any(|import| {
            import.module == Some(module)
                && import.kind == ImportKind::Selective
                && import.name == name
        }) {
            return None;
        }
        imports
            .iter()
            .find(|import| import.module == Some(module) && import.kind == ImportKind::Alias)
            .map(|import| import.name.as_str())
    };
    let written: Vec<_> = entry.generics[supplied..end]
        .iter()
        .map(|given| given.display_with_aliases(&alias).to_string())
        .collect();
    let suffix = written.join(", ");
    let insertion = if supplied == 0 {
        format!("<{suffix}>")
    } else {
        format!(", {suffix}")
    };
    edits.push((Span::empty(after.span().end), insertion));
    Some(edits)
}

/// What was replaced in an application's text.
#[derive(Default)]
pub struct SourceEdits {
    /// Byte ranges of replacement text, in rewritten and original source order.
    ranges: Vec<(std::ops::Range<usize>, Span)>,
    /// Where an `inject run_config` the application does not write starts in
    /// the rewritten text (`ParsedFile::supplied_configuration`, RUN-6).
    pub(crate) supplied_configuration: Option<u32>,
}

impl SourceEdits {
    /// Translate a rewritten byte offset to the original file. A replacement
    /// points at the value it replaced. An insertion has no on-disk location.
    pub fn original_offset(&self, offset: u32) -> Option<u32> {
        let byte = offset as usize;
        let preceding = self
            .ranges
            .partition_point(|(range, _)| range.start <= byte);
        let Some((range, original)) = self.ranges[..preceding].last() else {
            return Some(offset);
        };
        if byte < range.end {
            return (!original.is_empty()).then_some(original.start);
        }
        Some(original.end + (byte - range.end) as u32)
    }
}

/// The application file, its text with the supplied arguments and configuration,
/// and the edits that map it back to the original source.
/// `generics` is what [`inferred_generics`] gave, where the
/// entry's generic arguments are to be written too. On failure, the
/// message to print: a name the entry or the configuration has not, a
/// name given twice, or a value that is not one expression.
#[allow(clippy::too_many_arguments)]
pub(crate) fn replaced(
    sources: &SourceMap,
    files: &[ParsedFile],
    program: &Program,
    path: &str,
    arguments: &[Replacement],
    config: &[Replacement],
    generics: Option<&[(Span, String)]>,
    limits: Limits,
) -> Result<(FileId, String, SourceEdits), String> {
    let unread = || format!("the run statement of `{path}` could not be read for a replacement");
    for replacements in [arguments, config] {
        for (position, replacement) in replacements.iter().enumerate() {
            one_expression(replacement, limits)?;
            if replacements[..position]
                .iter()
                .any(|earlier| earlier.name == replacement.name)
            {
                return Err(format!("`{}` is replaced twice", replacement.name));
            }
        }
    }
    let application = program.module(path).ok_or_else(unread)?;
    let run = application.run_body.as_ref().ok_or_else(unread)?;
    let file = run.at.file;
    let root = &files
        .iter()
        .find(|parsed| parsed.file == file)
        .ok_or_else(unread)?
        .root;
    let mut changes = generics.unwrap_or_default().to_vec();

    // The entry's call: `counted(upto: 3)`.
    let ExprKind::Call {
        callee,
        arguments: given,
        ..
    } = &run.call.kind
    else {
        return Err(unread());
    };
    let Some((module, declaration)) = callee.declaration() else {
        return Err(unread());
    };
    let Some(Detail::Callable(signature)) = program.modules[module].details.get(declaration) else {
        return Err(unread());
    };
    let entry = Written {
        owner: format!(
            "the entry `{}`",
            program.modules[module].declarations[declaration].name
        ),
        what: "parameter",
        names: signature
            .parameters
            .iter()
            .map(|parameter| parameter.name.as_str())
            .collect(),
        given,
        close: run.call.at.span.end.saturating_sub(1),
    };
    // RUN-2: a replacement is "a constant checked against the type it
    // replaces", and a function is no constant (FN-1, FN-17).
    for Replacement { name, .. } in arguments {
        if matches!(
            signature.parameters[entry.place(name)?].ty,
            Type::Function(_)
        ) {
            return Err(format!(
                "{} takes a function for `{name}`, and a replacement is a constant: the run \
                 statement gives the function",
                entry.owner
            ));
        }
    }
    entry.changes(root, arguments, &mut changes)?;

    // RUN-6: the configuration what starts the application supplies,
    // over the defaults of its `inject run_config{...}`.
    let mut supplied = None;
    if !config.is_empty() {
        let fields = run_config_fields(program).ok_or_else(unread)?;
        for Replacement { name, .. } in config {
            if !fields.contains(&name.as_str()) {
                return Err(format!(
                    "the configuration `RunConfig` has no field `{name}`: it has {}",
                    fields.join(", ")
                ));
            }
        }
        let change = configuration_change(program, application, run.at.span.start, config)?;
        supplied = Some(change.0).filter(|span| *span == Span::empty(run.at.span.start));
        changes.push(change);
    }

    // Splice from the original text, recording the extent of each replacement.
    changes.sort_by_key(|(span, _)| std::cmp::Reverse((span.start, span.end)));
    let original = sources.file(file).text();
    let mut text = String::with_capacity(original.len());
    let mut edits = SourceEdits::default();
    let mut from = 0;
    for (span, with) in changes.into_iter().rev() {
        text.push_str(&original[from..span.start as usize]);
        let start = text.len();
        text.push_str(&with);
        if supplied == Some(span) {
            edits.supplied_configuration = Some(start as u32);
        }
        edits.ranges.push((start..text.len(), span));
        from = span.end as usize;
    }
    text.push_str(&original[from..]);
    Ok((file, text, edits))
}

/// The fields of core's `RunConfig`, the type of the capability
/// `run_config` (RUN-6, core's CAP-7), in the order core declares them.
/// `None` where the program has no core.
fn run_config_fields(program: &Program) -> Option<Vec<&str>> {
    let Type::Named {
        module,
        declaration,
        ..
    } = program.run_config_type()?
    else {
        return None;
    };
    match program.modules[module].details.get(declaration) {
        Some(Detail::Native(native)) => Some(
            native
                .properties
                .iter()
                .map(|property| property.name.as_str())
                .collect(),
        ),
        _ => None,
    }
}

/// The change of text that supplies `config` to the application
/// `module`'s run, `before` being where its run statement starts.
///
/// RUN-6: "what starts the application supplies its run's
/// configuration, and the application gives the fields that leaves out
/// their defaults, `inject run_config{length: 3s}` ... An `end` or a
/// `length` that what starts an application gives replaces a default of
/// either." The braces of the application's `inject run_config` are
/// written again: each default in the order written, a field supplied
/// in place of its default or after them, and a default `end` or
/// `length` left out where the other is supplied. Where the application
/// injects no `run_config`, an `inject run_config{...}` of the fields
/// supplied is written before the run statement.
fn configuration_change(
    program: &Program,
    module: &hgl_analyser::Module,
    before: u32,
    config: &[Replacement],
) -> Result<(Span, String), String> {
    // RUN-6: preserve the order and spelling of untouched defaults.
    let injected = module
        .store
        .iter()
        .find_map(|statement| Some((statement.at.file, statement.written(program).run_config?)));
    let mut entries = Vec::new();
    let mut target = None;
    if let Some((file, injection)) = injected {
        let source = program.source(file).ok_or_else(|| {
            format!(
                "the run configuration of `{}` could not be read for a replacement",
                module.path
            )
        })?;
        target = Some(
            injection
                .braces
                .unwrap_or_else(|| Span::empty(injection.name_end)),
        );
        for entry in injection.entries {
            entries.push((
                source.slice(entry.label).to_owned(),
                source.slice(entry.value).to_owned(),
            ));
        }
    }
    for Replacement { name, value } in config {
        let value = format!("({value})");
        match entries.iter_mut().find(|(field, _)| field == name) {
            Some(entry) => entry.1 = value,
            None => entries.push((name.clone(), value)),
        }
    }
    let supplied = |field: &str| config.iter().any(|replacement| replacement.name == field);
    for (given, other) in [("end", "length"), ("length", "end")] {
        if supplied(given) && !supplied(other) {
            entries.retain(|(field, _)| field != other);
        }
    }
    let written: Vec<String> = entries
        .iter()
        .map(|(field, value)| format!("{field}: {value}"))
        .collect();
    let braces = format!("{{{}}}", written.join(", "));
    Ok(match target {
        Some(span) => (span, braces),
        None => (
            Span::empty(before),
            format!("inject {RUN_CONFIG}{braces}\n"),
        ),
    })
}

#[cfg(test)]
mod comparison;

#[cfg(test)]
mod tests {
    use super::*;

    /// A module with an entry that takes two arguments, one that takes
    /// none, a generic one and one that takes a function.
    const TICKS: &str = concat!(
        "module demo.ticks\n",
        "export fn counted(const upto: i64, const every: duration = 1s) -> i64 {\n",
        "    cache count: i64 = 0\n",
        "    while count < upto {\n",
        "        count += 1\n",
        "        yield every: count\n",
        "    }\n",
        "}\n",
        "export fn once() -> i64 {\n",
        "    yield 1s: 1\n",
        "}\n",
        "export fn echo<T>(const value: T) -> T {\n",
        "    yield 1s: value\n",
        "}\n",
        "export fn named<T, U, const N: i64>(const tag: T, const value: U) -> U { yield 1s: value }\n",
        "export fn middle<T, const N: i64, U>(const tag: T, const value: U) -> U { yield 1s: value }\n",
        "export fn emit<const N: i64, const M: i64 = 2>(const value: i64 = 1) -> i64 { yield 1s: value }\n",
        "export fn second<T, U>(const tag: T, const value: U) -> U { yield 1s: value }\n",
        "export const fn square(n: i64) -> i64 => n * n\n",
        "export fn applied(g: const fn(i64) -> i64, const n: i64) -> i64 {\n",
        "    yield 1s: g(n)\n",
        "}\n",
        "export enum Side { buy, sell }\n",
        "export fn tagged<T, const TAG: Side = Side.buy>(const value: T) -> T {\n",
        "    yield 1s: value\n",
        "}\n",
        "export fn listed<T, const TAGS: list<Side> = [Side.buy]>(const value: T) -> T {\n",
        "    yield 1s: value\n",
        "}\n",
        "export fn kinded<T, const KIND: Type = type(Side.buy)>(const value: T) -> T {\n",
        "    yield 1s: value\n",
        "}\n",
    );

    /// The statements of an application that ends with the lines
    /// `statements`, once `arguments` and `config` are replaced in them:
    /// each line after its `use`s and its constant, joined by ` / `. Or
    /// the message that says why they are not.
    fn rewritten(statements: &str, arguments: &[&str], config: &[&str]) -> Result<String, String> {
        let application = format!(
            "application demo.app\nuse demo.ticks::{{counted, once, echo, second, square, applied, \
             tagged, listed, kinded, named, middle, emit}}\nuse demo.ticks as market\n\
             const opening: datetime = @2026-01-05T09:30:00Z\n{statements}\n"
        );
        let mut sources = SourceMap::new();
        let mut diagnostics = Diagnostics::new();
        let mut files = Vec::new();
        let program_files = [("ticks.hgl", TICKS), ("app.hgl", application.as_str())];
        for (name, text) in program_files.into_iter().chain(hgl_analyser::CORE_FILES) {
            let file = sources.add(name, text).unwrap();
            let tokens = lex(&sources, file, &mut diagnostics);
            literal::validate_literals(&sources, file, &tokens, &mut diagnostics);
            let parse = hgl_parser::parse(
                &sources,
                file,
                &tokens,
                Entry::SourceFile,
                Limits::DEFAULT,
                &mut diagnostics,
            );
            files.push(ParsedFile::new(file, &parse).with_source(sources.file(file).clone()));
        }
        let program = hgl_analyser::analyse(&files, &mut diagnostics);
        comparison::check(&program, "demo.app", &files);
        assert!(
            !diagnostics.has_errors(),
            "{:?}",
            diagnostics.as_slice().first().map(|first| &first.message)
        );
        let read = |given: &[&str]| -> Vec<Replacement> {
            given
                .iter()
                .map(|given| replacement(given).unwrap())
                .collect()
        };
        replaced(
            &sources,
            &files,
            &program,
            "demo.app",
            &read(arguments),
            &read(config),
            inferred_generics(&files, &program, "demo.app").as_deref(),
            Limits::DEFAULT,
        )
        .map(|(_, text, _)| text.lines().skip(4).collect::<Vec<_>>().join(" / "))
    }

    /// RUN-2: "replace an argument of its entry": the value the
    /// application wrote, by name or by position, is replaced, and an
    /// argument it left out is added by name.
    #[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow test")]
    #[test]
    fn an_argument_is_replaced_where_it_is_written_or_added() {
        assert_eq!(
            rewritten("eval counted(upto: 3)", &["upto=5"], &[]).unwrap(),
            "eval counted(upto: (5))"
        );
        assert_eq!(
            rewritten("eval counted(3, 2s)", &["every=1s", "upto = 5"], &[]).unwrap(),
            "eval counted((5), (1s))"
        );
        assert_eq!(
            rewritten("eval counted(3)", &["every=2s"], &[]).unwrap(),
            "eval counted(3, every: (2s))"
        );
        // After a trailing comma no comma is added.
        assert_eq!(
            rewritten("eval counted(3, )", &["every=2s"], &[]).unwrap(),
            "eval counted(3, every: (2s))"
        );
        // A value may hold an `=`, and names the application may use.
        assert_eq!(
            rewritten("eval counted(3)", &["upto=if 1 == 1 { 2 } else { 3 }"], &[]).unwrap(),
            "eval counted((if 1 == 1 { 2 } else { 3 }))"
        );
        // A member of the enum the place expects, and a tuple.
        assert_eq!(
            rewritten("eval counted(3)", &["upto=.most"], &[]).unwrap(),
            "eval counted((.most))"
        );
        assert_eq!(
            rewritten("eval counted(3)", &["upto=(1, 2)"], &[]).unwrap(),
            "eval counted(((1, 2)))"
        );
        // With none given the text is as it was.
        assert_eq!(
            rewritten("eval counted(3)", &[], &[]).unwrap(),
            "eval counted(3)"
        );
    }

    /// RUN-6: "what starts the application supplies its run's
    /// configuration, and the application gives the fields that leaves
    /// out their defaults, `inject run_config{length: 3s}`". A field
    /// supplied takes the place of its default or is written beside
    /// them; where the application injects no `run_config`, one is
    /// written before its run statement.
    #[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow test")]
    #[test]
    fn a_field_of_the_configuration_is_supplied_over_the_defaults() {
        assert_eq!(
            rewritten("eval counted(3)", &[], &["length=10s"]).unwrap(),
            "inject run_config{length: (10s)} / eval counted(3)"
        );
        assert_eq!(
            rewritten(
                "inject run_config{length: 1m}\nrun counted(3)",
                &["upto=4"],
                &["length=10s", "start=@2026-01-01T00:00:00Z"]
            )
            .unwrap(),
            "inject run_config{length: (10s), start: (@2026-01-01T00:00:00Z)} / run counted((4))"
        );
        // A default the application gives stands where nothing is
        // supplied for its field, and may name what the application
        // may.
        assert_eq!(
            rewritten(
                "inject run_config{start: opening}\neval once()",
                &[],
                &["length=1s"]
            )
            .unwrap(),
            "inject run_config{start: opening, length: (1s)} / eval once()"
        );
        // `inject run_config` with no braces is given them.
        assert_eq!(
            rewritten(
                "inject run_config, global_state\nput(global_state, \"k\", 1)\neval once()",
                &[],
                &["start=opening"]
            )
            .unwrap(),
            "inject run_config{start: (opening)}, global_state / put(global_state, \"k\", 1) / \
             eval once()"
        );
    }

    /// RUN-6: "An `end` or a `length` that what starts an application
    /// gives replaces a default of either."
    #[test]
    fn an_end_or_a_length_supplied_replaces_a_default_of_either() {
        assert_eq!(
            rewritten(
                "inject run_config{start: opening, length: 3s}\neval once()",
                &[],
                &["end=@2026-01-06T00:00:00Z"]
            )
            .unwrap(),
            "inject run_config{start: opening, end: (@2026-01-06T00:00:00Z)} / eval once()"
        );
        assert_eq!(
            rewritten(
                "inject run_config{end: @2026-01-06T00:00:00Z}\neval once()",
                &[],
                &["length=2s"]
            )
            .unwrap(),
            "inject run_config{length: (2s)} / eval once()"
        );
        // Both supplied are both the run's, which refuses them
        // (`run.end_and_length`, core's CRUN-2).
        assert_eq!(
            rewritten(
                "inject run_config{length: 3s}\neval once()",
                &[],
                &["end=@2026-01-06T00:00:00Z", "length=2s"]
            )
            .unwrap(),
            "inject run_config{length: (2s), end: (@2026-01-06T00:00:00Z)} / eval once()"
        );
    }

    /// The generic arguments an entry's call infers are written for
    /// the second read, after the entry's name: a replacement is then
    /// read as the argument it replaces was expected. Those the
    /// application wrote are left as they are.
    #[test]
    fn inferred_generic_arguments_are_written() {
        assert_eq!(
            rewritten("eval echo(value: 3)", &["value=4"], &[]).unwrap(),
            "eval echo<i64>(value: (4))"
        );
        assert_eq!(
            rewritten(
                "inject run_config{length: 1m}\neval echo(2.5)",
                &["value=3"],
                &[]
            )
            .unwrap(),
            "inject run_config{length: 1m} / eval echo<f64>((3))"
        );
        assert_eq!(
            rewritten("eval echo<i64>(value: 3)", &["value=4"], &[]).unwrap(),
            "eval echo<i64>(value: (4))"
        );
    }

    /// RUN-2, GEN-8.2: pin the inferred suffix before replacing its evidence.
    #[test]
    fn a_partial_entry_keeps_its_inferred_suffix() {
        let replace = |call| rewritten(call, &["value=3"], &[]).unwrap();
        let explicit = replace("eval second<i64, f64>(1, 2.5)");
        assert_eq!(explicit, "eval second<i64, f64>(1, (3))");
        assert_eq!(replace("eval second<i64>(1, 2.5)"), explicit);
        assert_eq!(
            replace("eval second<i64,>(1, 2.5)"),
            "eval second<i64, f64,>(1, (3))"
        );
    }

    /// RUN-2, GEN-8c, GEN-8d: moving a named value to reach an inferred
    /// type or default may leave an empty list for the replacement.
    #[test]
    fn a_named_generic_value_is_not_duplicated() {
        for (call, expected) in [
            (
                "eval named<i64>(1, 2.5, N: 4)",
                "eval named<i64, f64>(1, (3), N: 4)",
            ),
            (
                "eval middle<i64>(1, 2.5, N: 4)",
                "eval middle<i64, 4, f64>(1, (3))",
            ),
            ("eval emit(N: 4)", "eval emit<4, 2>(value: (3))"),
        ] {
            let written = rewritten(call, &["value=3"], &[]).unwrap();
            assert_eq!(written, expected);
            assert_eq!(rewritten(&written, &[], &[]).unwrap(), expected);
        }
    }

    /// UNIT-2, TYPE-7, TYPE-18: a value argument is written as source of the
    /// application's file: an enum's member through the module's alias, alone
    /// and in a list, and a type as an expression of `Type`.
    #[test]
    fn inferred_value_arguments_are_source() {
        for (entry, generics) in [
            ("tagged", "market::Side, market::Side.buy"),
            ("listed", "market::Side, [market::Side.buy]"),
            (
                "kinded",
                "market::Side, type({ var type_argument: market::Side / type_argument })",
            ),
        ] {
            let written = rewritten(
                &format!("eval {entry}(market::Side.buy)"),
                &["value=.sell"],
                &[],
            )
            .unwrap();
            assert_eq!(written, format!("eval {entry}<{generics}>((.sell))"));
            // The analyser accepts it, and it infers nothing more.
            let again = rewritten(&written.replace(" / ", "\n"), &[], &[]).unwrap();
            assert_eq!(again, written);
        }
    }

    /// A replacement names a parameter of the entry or a field of the
    /// configuration, once, and its value is one expression.
    #[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow test")]
    #[test]
    fn a_replacement_that_cannot_be_made_says_why() {
        for (arguments, config, message) in [
            (
                &["limit=4"][..],
                &[][..],
                "the entry `counted` has no parameter `limit`: it has upto, every",
            ),
            (
                &[],
                &["until=4"],
                "the configuration `RunConfig` has no field `until`: it has start, end, length",
            ),
            (&["upto=1", "upto=2"], &[], "`upto` is replaced twice"),
            (
                &[],
                &["length=1s", "length=2s"],
                "`length` is replaced twice",
            ),
            // Text that would add an argument of its own.
            (
                &["upto=3, every: 2s"],
                &[],
                "the value of `upto`, `3, every: 2s`, is not one HGL expression: expected `,` or `)`, found `:`",
            ),
            // A tuple with no parentheses of its own, and two values.
            (
                &["upto=3, 4"],
                &[],
                "the value of `upto`, `3, 4`, is not one HGL expression",
            ),
            (
                &["upto=3) + (4"],
                &[],
                "the value of `upto`, `3) + (4`, is not one HGL expression",
            ),
            (
                &["upto=3 # three"],
                &[],
                "the value of `upto`, `3 # three`, is not one HGL expression: expected `)`, found end of file",
            ),
            (
                &["upto=let x = 3"],
                &[],
                "the value of `upto`, `let x = 3`, is not one HGL expression: expected an expression, found `let`",
            ),
        ] {
            assert_eq!(
                rewritten("eval counted(3)", arguments, config).unwrap_err(),
                message
            );
        }
        assert_eq!(
            rewritten("eval once()", &["upto=3"], &[]).unwrap_err(),
            "the entry `once` has no parameter `upto`: it has none"
        );
    }

    /// RUN-2, FN-1: a replacement is "a constant checked against the type
    /// it replaces", and what a function parameter takes is no constant. The
    /// entry's other arguments are replaced as they are for any entry.
    #[test]
    fn a_function_the_entry_takes_is_not_replaced() {
        assert_eq!(
            rewritten("eval applied(square, 3)", &["g=square"], &[]).unwrap_err(),
            "the entry `applied` takes a function for `g`, and a replacement is a constant: the \
             run statement gives the function"
        );
        assert_eq!(
            rewritten("eval applied(square, 3)", &["n=4"], &[]).unwrap(),
            "eval applied(square, (4))"
        );
    }

    /// RUN-6: the CLI also replaces multiline configurations and an
    /// injection in a later position. Keep the grouped value intact.
    #[test]
    fn configuration_sites_among_other_injections() {
        assert_eq!(
            rewritten(
                "inject global_state, run_config{\n    start: (opening), length: 2s\n}\neval once()",
                &[],
                &["length=4s"]
            )
            .unwrap(),
            "inject global_state, run_config{start: (opening), length: (4s)} / eval once()"
        );
    }

    /// `NAME=VALUE`: the first `=` ends the name.
    #[test]
    fn a_replacement_is_a_name_and_a_value() {
        let read = replacement("flag = a == b").unwrap();
        assert_eq!(
            (read.name.as_str(), read.value.as_str()),
            ("flag", "a == b")
        );
        assert_eq!(
            replacement("upto").unwrap_err(),
            "a replacement is NAME=VALUE"
        );
        assert_eq!(
            replacement("=3").unwrap_err(),
            "`` is no name of a parameter or a field"
        );
        assert_eq!(
            replacement("a.b=3").unwrap_err(),
            "`a.b` is no name of a parameter or a field"
        );
        assert_eq!(
            replacement("upto=").unwrap_err(),
            "`upto` is given no value"
        );
    }
}
