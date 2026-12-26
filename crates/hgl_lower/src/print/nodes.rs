//! Stable text of written nodes and their code after the graph dump (#3002, #3296).

use std::fmt::Write;

use super::{Printer, at};
use crate::Lowered;
use crate::code::{Block, Change, StatementKind};
use crate::nodes::{Demand, Guard, Node, Role, Selects, Work};

/// Print each node, optionally restricted to one module. Only non-default
/// flags and nonempty lists appear (TIME-3, TIME-4, FN-20).
pub fn nodes(lowered: &Lowered, only: Option<usize>) -> String {
    node_dump(lowered, only, true)
}

/// The interface-only projection keeps the N1 goldens independent of
/// the statement and guard goldens (#3002, #3296).
#[cfg(test)]
pub(crate) fn node_headers(lowered: &Lowered, only: Option<usize>) -> String {
    node_dump(lowered, only, false)
}

fn node_dump(lowered: &Lowered, only: Option<usize>, code: bool) -> String {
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
        printer.node(&mut out, node, code);
    }
    out
}

impl Printer<'_> {
    fn node(&self, out: &mut String, node: &Node, code: bool) {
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
                block(out, &start.code, 4);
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
                            writeln!(out, "    holds typed {}", at(value.typed().at))
                        }
                    }
                    .expect("writing a string");
                }
                block(out, &handler.body.code, 4);
            }
        }
        if let Some(stop) = &node.stop {
            let _ = writeln!(out, "  stop {}", at(stop.source.at));
            if code {
                block(out, &stop.code, 4);
            }
        }
        if let Some(refusal) = node.refusal {
            let _ = writeln!(out, "  refused {:?} {}", refusal.reason, at(refusal.at));
        }
    }
}

fn block(out: &mut String, code: &Block, indent: usize) {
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
                let _ = writeln!(
                    out,
                    "publish out{root} whole typed {}",
                    at(value.typed().at)
                );
            }
            StatementKind::Let { local, bind, value } => {
                let _ = writeln!(out, "let #{local} {bind:?} typed {}", at(value.typed().at));
            }
            StatementKind::If(choice) => {
                let _ = writeln!(out, "if typed {}", at(choice.cond.typed().at));
                block(out, &choice.then, indent + 2);
                if let Some(otherwise) = &choice.otherwise {
                    let _ = writeln!(out, "{pad}else");
                    block(out, otherwise, indent + 2);
                }
            }
        }
    }
}
