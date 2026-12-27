//! Stable text of written nodes and their code after the graph dump (#3002, #3296).

use std::fmt::Write;

use super::{Printer, at};
use crate::Lowered;
use crate::code::{Block, Change, StatementKind, Value, ValueKind};
use crate::nodes::{Demand, Guard, Node, Role, Selects, Work};

/// Print each node, optionally restricted to one module. Only non-default
/// flags and nonempty lists appear (TIME-3, TIME-4, FN-20).
pub fn nodes(lowered: &Lowered, only: Option<usize>) -> String {
    node_dump(lowered, only, true, true)
}

/// The interface-only projection keeps the N1 goldens independent of
/// the statement and guard goldens (#3002, #3296).
#[cfg(test)]
pub(crate) fn node_headers(lowered: &Lowered, only: Option<usize>) -> String {
    node_dump(lowered, only, false, false)
}

/// The N2 projection records value sites independently of their contents.
#[cfg(test)]
pub(crate) fn node_actions(lowered: &Lowered, only: Option<usize>) -> String {
    node_dump(lowered, only, true, false)
}

fn node_dump(lowered: &Lowered, only: Option<usize>, code: bool, values: bool) -> String {
    let nodes: Vec<_> = lowered
        .nodes
        .iter()
        .filter(|node| only.is_none_or(|module| module == node.of.declaration.0))
        .collect();
    let mut out = format!("=== nodes {}\n", nodes.len());
    let printer = Printer::new(lowered.program);
    for node in nodes {
        let (module, declaration) = node.of.declaration;
        let written = &lowered.program.modules[module].declarations[declaration];
        let mut label = String::from("node");
        if let Some(instance) = &node.of.instance {
            let _ = write!(label, " of `{instance}`");
        }
        if let Some(number) = node.of.reads {
            let _ = write!(label, " reader {number}");
        }
        out.push_str(&hgl_analyser::dump_owner(
            lowered.program,
            module,
            &label,
            &written.name,
            node.at,
        ));
        printer.node(&mut out, node, code, values);
    }
    out
}

impl Printer<'_> {
    fn node(&self, out: &mut String, node: &Node, code: bool, values: bool) {
        for (id, local) in node.locals.iter().enumerate() {
            let _ = write!(out, "  {}#{id}: {}", local.name, self.ty(&local.ty));
            if local.role != Role::Plain {
                let _ = write!(out, " {:?}", local.role);
            }
            out.push('\n');
        }
        if !node.settings.is_empty() {
            let _ = writeln!(out, "  settings {:?}", node.settings);
        }
        for input in &node.inputs {
            let _ = write!(out, "  input #{}", input.local);
            for (set, flag) in [
                (input.reference, " ref"),
                (input.active, " active"),
                (input.switched, " switched"),
                (input.required == Demand::Valid, " valid"),
            ] {
                if set {
                    out.push_str(flag);
                }
            }
            for read in &input.reads {
                let _ = write!(
                    out,
                    " read {:?} {} -> {} {}",
                    read.kind,
                    self.ty(&read.input),
                    self.ty(&read.ty),
                    at(read.at)
                );
            }
            out.push('\n');
        }
        if let Some(output) = &node.output {
            let reference = if output.reference { "ref " } else { "" };
            let _ = writeln!(out, "  output {reference}{}", self.ty(&output.ty));
        }
        for cell in &node.cells {
            let _ = write!(out, "  {:?} #{} {}", cell.kept, cell.local, at(cell.at));
            if cell.first.is_some() {
                out.push_str(" first typed");
            }
            out.push('\n');
        }
        for injected in &node.injected {
            let _ = writeln!(
                out,
                "  inject {:?} #{} {}",
                injected.kind,
                injected.local,
                at(injected.at)
            );
        }
        if let Some((timer, id)) = node.timer {
            let _ = writeln!(out, "  timer {timer:?} #{id}");
        }
        for check in &node.checks {
            let line = &check.line;
            let _ = write!(
                out,
                "  expect {:?} raises {:?} {}",
                line.written,
                line.code,
                at(line.at)
            );
            if !check.reads.is_empty() {
                let _ = write!(out, " reads {:?}", check.reads);
            }
            out.push('\n');
        }
        if let Some(start) = &node.start {
            let _ = writeln!(out, "  start {}", at(start.source.at));
            if code {
                self.actions(out, &start.code, 4, values);
            }
        }
        let Work::Handlers(handlers) = &node.work;
        for handler in handlers {
            let _ = write!(out, "  when {}", at(handler.body.source.at));
            if handler.selects != Selects::Every {
                let _ = write!(out, " selects {:?}", handler.selects);
            }
            if handler.scheduled {
                out.push_str(" scheduled");
            }
            let required: Vec<_> = handler.required().collect();
            if !required.is_empty() {
                let _ = write!(out, " valid {:?}", required);
            }
            if !handler.conditions.is_empty() {
                let _ = write!(out, " conditions {:?}", handler.conditions);
            }
            out.push('\n');
            if code {
                for guard in &handler.guards {
                    match guard {
                        Guard::Woken(wake) => writeln!(out, "    woken {wake:?}"),
                        Guard::Valid(local) => writeln!(out, "    valid #{local}"),
                        Guard::Modified(named) => writeln!(out, "    modified {named:?}"),
                        Guard::Holds(value) => {
                            out.push_str("    holds ");
                            self.site(out, value, 6, values);
                            Ok(())
                        }
                    }
                    .expect("writing a string");
                }
                self.actions(out, &handler.body.code, 4, values);
            }
        }
        if let Some(stop) = &node.stop {
            let _ = writeln!(out, "  stop {}", at(stop.source.at));
            if code {
                self.actions(out, &stop.code, 4, values);
            }
        }
        if let Some(refusal) = node.refusal {
            let _ = writeln!(out, "  refused {:?} {}", refusal.reason, at(refusal.at));
        }
    }

    fn actions(&self, out: &mut String, code: &Block, indent: usize, values: bool) {
        let pad = " ".repeat(indent);
        for statement in &code.statements {
            let _ = write!(out, "{pad}{} ", at(statement.at));
            match &statement.kind {
                StatementKind::Typed(_) => out.push_str("typed\n"),
                StatementKind::Leave => out.push_str("leave\n"),
                StatementKind::Publish {
                    to,
                    change: Change::Whole(value),
                } => {
                    let root = to.root.map(|id| format!("#{id}")).unwrap_or_default();
                    let _ = write!(out, "publish out{root} whole ");
                    self.site(out, value, indent + 2, values);
                }
                StatementKind::Let { local, bind, value } => {
                    let _ = write!(out, "let #{local} {bind:?} ");
                    self.site(out, value, indent + 2, values);
                }
                StatementKind::If(choice) => {
                    out.push_str("if ");
                    self.site(out, &choice.cond, indent + 2, values);
                    self.actions(out, &choice.then, indent + 2, values);
                    if let Some(otherwise) = &choice.otherwise {
                        let _ = writeln!(out, "{pad}else");
                        self.actions(out, otherwise, indent + 2, values);
                    }
                }
            }
        }
    }

    fn site(&self, out: &mut String, value: &Value, indent: usize, values: bool) {
        if !values {
            let _ = writeln!(out, "typed {}", at(value.at));
            return;
        }
        let _ = write!(out, "{} {} ", at(value.at), self.ty(&value.ty));
        if value.fails {
            out.push_str("fails ");
        }
        if value.changes {
            out.push_str("changes ");
        }
        let pad = " ".repeat(indent);
        let child = |out: &mut String, value: &Value| {
            out.push_str(&pad);
            self.site(out, value, indent + 2, true);
        };
        use ValueKind as K;
        match &value.kind {
            K::Typed(_) => out.push_str("typed\n"),
            K::Literal(c) => {
                let _ = writeln!(out, "literal {c:?}");
            }
            K::Read(id) => {
                let _ = writeln!(out, "read #{id}");
            }
            K::Proved(id) => {
                let _ = writeln!(out, "proved #{id}");
            }
            K::Ask(op, inputs) => {
                let _ = writeln!(out, "ask {op:?} {inputs:?}");
            }
            K::Convert(of) => {
                out.push_str("convert\n");
                child(out, of);
            }
            K::OrNull(of) => {
                out.push_str("or null\n");
                child(out, of);
            }
            K::Not(of) => {
                out.push_str("not\n");
                child(out, of);
            }
            K::Take(how, of) => {
                let _ = writeln!(out, "take {how:?}");
                child(out, of);
            }
            K::TestNull(of, equal, test) => {
                let _ = writeln!(
                    out,
                    "test {} null {test:?}",
                    if *equal { "==" } else { "!=" }
                );
                child(out, of);
            }
            K::And(left, right) | K::Or(left, right) => {
                out.push_str(if matches!(value.kind, K::And(..)) {
                    "and\n"
                } else {
                    "or\n"
                });
                child(out, left);
                child(out, right);
            }
            K::If(arms, flow) => {
                let _ = writeln!(out, "if {flow:?}");
                child(out, &arms.cond);
                child(out, &arms.then);
                if let Some(arm) = &arms.otherwise {
                    child(out, arm);
                }
            }
            K::Do(block, tail, flow) => {
                let _ = writeln!(out, "do {flow:?}");
                self.actions(out, block, indent, true);
                if let Some(tail) = tail {
                    child(out, tail);
                }
            }
        }
    }
}
