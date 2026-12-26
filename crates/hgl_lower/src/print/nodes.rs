//! Stable text of written nodes after the graph dump (#3002). Typed
//! hooks are identified by their place until their statements are lowered.

use std::fmt::Write;

use super::{Printer, at};
use crate::Lowered;
use crate::nodes::{Demand, Node, Role, Selects, Work};

/// Print each node, optionally restricted to one module. Only non-default
/// flags and nonempty lists appear (TIME-3, TIME-4, FN-20).
pub fn nodes(lowered: &Lowered, only: Option<usize>) -> String {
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
        printer.node(&mut out, node);
    }
    out
}

impl Printer<'_> {
    fn node(&self, out: &mut String, node: &Node) {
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
        if let Some(start) = node.start {
            let _ = writeln!(out, "  start {}", at(start.at));
        }
        let Work::Handlers(handlers) = &node.work;
        for handler in handlers {
            let _ = write!(out, "  when {}", at(handler.body.at));
            if handler.selects != Selects::Every {
                let _ = write!(out, " selects {:?}", handler.selects);
            }
            if handler.scheduled {
                out.push_str(" scheduled");
            }
            if !handler.required.is_empty() {
                let _ = write!(out, " valid {:?}", handler.required);
            }
            if !handler.conditions.is_empty() {
                let _ = write!(out, " conditions {:?}", handler.conditions);
            }
            out.push('\n');
        }
        if let Some(stop) = node.stop {
            let _ = writeln!(out, "  stop {}", at(stop.at));
        }
        if let Some(refusal) = node.refusal {
            let _ = writeln!(out, "  refused {:?} {}", refusal.reason, at(refusal.at));
        }
    }
}
