//! Stable text of written nodes and value functions and their code, after
//! the graph dump (#3002, #3296, #3782).

use std::cell::RefCell;
use std::fmt::Write;

use hgl_diagnostics::Location;

use super::{Forms, Printer, Typed, UNPLANNED, at};
use crate::Lowered;
use crate::code::{
    Append, Block, Call, Change, Collection, Function, Instance, Move, Otherwise, Over, Raises,
    ResultOp, Source, Statement, StatementKind, Step, Target, Value, ValueKind,
};
use crate::nodes::{Demand, Guard, Local, Next, Node, Role, Selects, Stages, Work};
use crate::references::follow::Path;

/// Print each node, optionally restricted to one module, after a count of the
/// typed statements and values in them, and of those with a plan. Only non-default
/// flags and nonempty lists appear (TIME-3, TIME-4, FN-20).
pub fn nodes(lowered: &Lowered, only: Option<usize>) -> String {
    super::by_view(lowered, only, |view, module| {
        node_dump(view, module, true, true)
    })
}

/// The interface-only projection keeps the N1 goldens independent of
/// the statement and guard goldens (#3002, #3296). Its heading has no count of code.
#[cfg(test)]
pub(crate) fn node_headers(lowered: &Lowered, only: Option<usize>) -> String {
    node_dump(lowered, only, false, false)
}

/// The N2 projection records value sites independently of their contents. Its heading
/// has no count of them.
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
    let typed = Typed::default();
    let printer = Printer::new(lowered.program)
        .with_instances(&lowered.instances)
        .counting(&typed);
    let mut body = String::new();
    for node in &nodes {
        let instance = node.of.instance.as_deref();
        let place = (node.of.declaration, node.at);
        body.push_str(&owner(lowered, "node", place, instance, node.of.reads));
        printer.node(&mut body, node, code, values);
    }
    let mut out = format!("=== nodes {}", nodes.len());
    if code && values {
        let _ = write!(out, " {}", typed.heading());
    }
    out.push('\n');
    out + &body
}

/// The typed statements and values in the nodes and value functions of a module, a line
/// for each plan that stands beside some (#5559).
#[cfg(test)]
pub(crate) fn typed_forms(lowered: &Lowered, module: usize) -> Vec<(String, usize)> {
    let typed = Typed::default();
    let printer = Printer::new(lowered.program).counting(&typed);
    let printer = printer.with_instances(&lowered.instances);
    let mut text = String::new();
    for node in lowered.nodes.iter() {
        if node.of.declaration.0 == module {
            printer.node(&mut text, node, true, true);
        }
    }
    for function in lowered.functions.iter() {
        if function.of.declaration.0 == module {
            printer.function(&mut text, function);
        }
    }
    table(&typed)
}

/// The same for the statements of `block` alone.
#[cfg(test)]
pub(crate) fn typed_forms_of(lowered: &Lowered, block: &Block) -> Vec<(String, usize)> {
    let typed = Typed::default();
    let printer = Printer::new(lowered.program).counting(&typed);
    let printer = printer.with_instances(&lowered.instances);
    printer.actions(&mut String::new(), block, 0, true);
    table(&typed)
}

/// Each form of `typed` with how many there are, the statements first.
#[cfg(test)]
fn table(typed: &Typed) -> Vec<(String, usize)> {
    let of = |what: &str, forms: &RefCell<Forms>| -> Vec<_> {
        let forms = forms.borrow();
        let each = forms.iter();
        each.map(|(name, count)| (format!("{what} {name}"), *count))
            .collect()
    };
    let mut found = of("statement", &typed.statements);
    found.extend(of("value", &typed.values));
    found
}

/// Counts one more of the form `name`.
fn count(forms: &RefCell<Forms>, name: String) {
    *forms.borrow_mut().entry(name).or_default() += 1;
}

/// The name of the plan beside a typed statement.
fn statement_form(statement: &Statement) -> &'static str {
    match statement.action() {
        StatementKind::Let { .. } => "let",
        StatementKind::Var { .. } => "var",
        StatementKind::Set { .. } => "set",
        StatementKind::SetPart { .. } => "set part",
        StatementKind::Designate { .. } => "designate",
        StatementKind::Do { .. } => "do",
        StatementKind::Append { .. } => "append",
        StatementKind::While { .. } => "while",
        StatementKind::For { .. } => "for",
        StatementKind::Switch { .. } => "switch",
        StatementKind::If(_) => "if",
        StatementKind::Publish { .. } => "publish",
        StatementKind::Leave => "leave",
        StatementKind::Give(_) => "give",
        StatementKind::Typed(_) => UNPLANNED,
    }
}

/// The names of the plans beside a typed value.
fn value_form(value: &Value) -> String {
    let plans = [
        ("wake", value.waking().is_some()),
        ("outcome", value.result_op().is_some()),
        ("compare", value.compare().is_some()),
        ("make", value.make().is_some()),
        ("collection", value.collection().is_some()),
        ("enum", value.enum_from().is_some()),
        ("member", value.member().is_some()),
        ("part", value.part().is_some()),
    ];
    let held = plans.iter().filter(|(_, held)| *held);
    let names: Vec<_> = held.map(|(name, _)| *name).collect();
    if names.is_empty() {
        UNPLANNED.to_owned()
    } else {
        names.join(" and ")
    }
}

/// Print each value function, optionally restricted to one module, after a
/// count of the typed statements and values that remain in them, and of those with a
/// plan (#3782).
pub fn functions(lowered: &Lowered, only: Option<usize>) -> String {
    super::by_view(lowered, only, function_dump)
}

fn function_dump(lowered: &Lowered, only: Option<usize>) -> String {
    let functions: Vec<_> = lowered
        .functions
        .iter()
        .filter(|function| only.is_none_or(|module| module == function.of.declaration.0))
        .collect();
    let typed = Typed::default();
    let printer = Printer::new(lowered.program)
        .with_instances(&lowered.instances)
        .counting(&typed);
    let mut body = String::new();
    for function in &functions {
        let instance = function.of.instance.as_deref();
        let place = (function.of.declaration, function.at);
        body.push_str(&owner(lowered, "function", place, instance, None));
        printer.function(&mut body, function);
    }
    format!(
        "=== functions {} {}\n{body}",
        functions.len(),
        typed.heading()
    )
}

/// The heading of what lowering gives of a declaration, a `kind`: its
/// instance (GEN-2) and the number of its input variant (ERR-15), if any.
fn owner(
    lowered: &Lowered,
    kind: &str,
    ((module, declaration), at): ((usize, usize), Location),
    instance: Option<&str>,
    reader: Option<usize>,
) -> String {
    let written = &lowered.program.modules[module].declarations[declaration];
    let mut label = String::from(kind);
    if let Some(instance) = instance {
        let _ = write!(label, " of `{instance}`");
    }
    if let Some(number) = reader {
        let _ = write!(label, " reader {number}");
    }
    hgl_analyser::dump_owner(lowered.program, module, &label, &written.name, at)
}

impl Printer<'_> {
    fn function(&self, out: &mut String, function: &Function) {
        self.locals(out, "", &function.locals, function.parameters);
        if let Some(result) = &function.result {
            let _ = writeln!(out, "  gives {}", self.ty(result));
        }
        for (set, what) in [
            (function.propagates.result, "a result's error"),
            (function.propagates.nullable, "a null's error"),
        ] {
            if set {
                let _ = writeln!(out, "  propagates {what}");
            }
        }
        if !function.checks.is_empty() {
            self.locals(out, "check ", &function.checked, function.parameters);
        }
        for check in &function.checks {
            let _ = write!(
                out,
                "  expect {:?} raises {:?}{} {} holds ",
                check.written,
                check.code,
                match function.raises {
                    Raises::Fails => "",
                    Raises::GivesErr => " as err",
                },
                at(check.at)
            );
            self.site(out, &check.holds, 6, true);
        }
        out.push_str("  body\n");
        self.actions(out, &function.body, 4, true);
    }

    /// The first `parameters` of the locals are marked.
    fn locals(&self, out: &mut String, of: &str, locals: &[Local], parameters: usize) {
        for (id, local) in locals.iter().enumerate() {
            let _ = write!(out, "  {of}{}#{id}: {}", local.name, self.ty(&local.ty));
            if id < parameters {
                out.push_str(" Parameter");
            }
            if local.role != Role::Plain {
                let _ = write!(out, " {:?}", local.role);
            }
            out.push('\n');
        }
    }

    fn node(&self, out: &mut String, node: &Node, code: bool, values: bool) {
        self.locals(out, "", &node.locals, 0);
        if !node.settings.is_empty() {
            let _ = writeln!(out, "  settings {:?}", node.settings);
        }
        for input in &node.inputs {
            let _ = write!(out, "  input #{}", input.local);
            for (set, flag) in [
                (input.reference, " ref"),
                (input.active, " active"),
                (input.switched, " switched"),
                (input.paused, " paused"),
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
            cell.initial
                .iter()
                .for_each(|first| self.count_unshown(first));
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
            self.count_unshown(&check.holds);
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
        let handlers: &[crate::nodes::Handler] = match &node.work {
            Work::Handlers(handlers) => handlers.as_slice(),
            Work::Source(body) => {
                self.stages(out, body, code, values);
                &[]
            }
        };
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

    /// The body of a source, each stage by its number with what follows it.
    fn stages(&self, out: &mut String, body: &Stages, code: bool, values: bool) {
        let _ = writeln!(
            out,
            "  source stages {} held {:?}",
            body.stages.len(),
            body.held
        );
        if let Some(refusal) = body.refusal {
            let _ = writeln!(out, "  refused {:?} {}", refusal.why, at(refusal.at));
        }
        if !code {
            return;
        }
        for (number, stage) in body.stages.iter().enumerate() {
            let _ = writeln!(out, "    stage {number}");
            self.actions(out, &stage.code, 6, values);
            out.push_str("      ");
            match &stage.next {
                Next::End => out.push_str("end\n"),
                Next::Go(next) => {
                    let _ = writeln!(out, "go {next}");
                }
                Next::Choose {
                    cond,
                    then,
                    otherwise,
                } => {
                    let _ = write!(out, "choose {then} else {otherwise} ");
                    self.site(out, cond, 8, values);
                }
                Next::Yield {
                    moment,
                    time,
                    publication,
                    change,
                    at: site,
                    then,
                } => {
                    let _ = write!(out, "yield {} then {then} {moment:?} ", at(*site));
                    self.site(out, time, 8, values);
                    let _ = write!(out, "        {publication:?} ");
                    self.site(out, change, 8, values);
                }
                Next::Enter {
                    nth,
                    over,
                    in_place,
                    pass,
                } => {
                    let _ = write!(out, "enter loop {nth} then {pass}");
                    if let Some(local) = in_place {
                        let _ = write!(out, " in place #{local}");
                    }
                    match over {
                        Over::Range { from, to } => {
                            out.push_str(" from ");
                            self.site(out, from, 8, values);
                            out.push_str("        to ");
                            self.site(out, to, 8, values);
                        }
                        Over::Values { value, .. } => {
                            out.push_str(" over ");
                            self.site(out, value, 8, values);
                        }
                    }
                }
                Next::Pass {
                    nth,
                    binds,
                    body,
                    after,
                } => {
                    let _ = writeln!(out, "pass loop {nth} {binds:?} then {body} after {after}");
                }
            }
        }
    }

    fn actions(&self, out: &mut String, code: &Block, indent: usize, values: bool) {
        for statement in &code.statements {
            self.action(out, statement, &statement.kind, indent, values);
        }
    }

    /// Print `kind`, which is what `statement` is or the plan beside it.
    fn action(
        &self,
        out: &mut String,
        statement: &Statement,
        kind: &StatementKind,
        indent: usize,
        values: bool,
    ) {
        let pad = " ".repeat(indent);
        let _ = write!(out, "{pad}{} ", at(statement.at));
        match kind {
            StatementKind::Typed(_) => {
                if let Some(typed) = self.typed {
                    count(&typed.statements, statement_form(statement).to_owned());
                    self.count_statement_plan(statement);
                }
                out.push_str("typed\n");
            }
            StatementKind::Var { local, value } => {
                let _ = write!(out, "var #{local}");
                if let Some(value) = value {
                    out.push(' ');
                    self.site(out, value, indent + 2, values);
                } else {
                    out.push('\n');
                }
            }
            StatementKind::Set { local, value } => {
                let _ = write!(out, "set #{local} ");
                self.site(out, value, indent + 2, values);
            }
            StatementKind::SetPart {
                local, path, value, ..
            } => {
                let _ = write!(out, "set part of #{local} ");
                self.site(out, value, indent + 2, values);
                self.count_steps(path);
            }
            StatementKind::Designate {
                local,
                path,
                leaves,
            } => {
                let _ = writeln!(out, "designate #{local} leaves {leaves}");
                match path {
                    Path::Position { index: by, .. } | Path::Element(by) | Path::Key(by) => {
                        self.count_unshown(by);
                    }
                    Path::Sample | Path::Whole | Path::Field(_) => {}
                }
            }
            StatementKind::Do { effect, value } => {
                let _ = write!(out, "do {effect:?} ");
                self.site(out, value, indent + 2, values);
            }
            StatementKind::Append { local, kind, parts } => {
                let operation = match kind {
                    Append::Text => "text",
                    Append::Bytes(_) => "bytes",
                };
                let _ = writeln!(out, "append #{local} {operation}");
                for part in parts {
                    let _ = write!(out, "{pad}  ");
                    self.site(out, part, indent + 4, values);
                }
                // EXPR-18, ERR-17. The receiver is checked after the right operand.
                if let Append::Bytes(Some(site)) = kind {
                    let _ = writeln!(out, "{pad}  check non-null {}", at(*site));
                }
            }
            StatementKind::While { cond, body, .. } => {
                out.push_str("while ");
                self.site(out, cond, indent + 2, values);
                self.actions(out, body, indent + 2, values);
            }
            StatementKind::For { binds, over, body } => {
                out.push_str("for");
                for (id, bind) in binds {
                    let _ = write!(out, " #{id} {bind:?}");
                }
                match over {
                    Over::Range { from, to } => {
                        out.push_str(" from ");
                        self.site(out, from, indent + 2, values);
                        let _ = write!(out, "{pad}to ");
                        self.site(out, to, indent + 2, values);
                    }
                    Over::Values { value, temporary } => {
                        out.push_str(if *temporary { " temporary " } else { " over " });
                        self.site(out, value, indent + 2, values);
                    }
                }
                self.actions(out, body, indent + 2, values);
            }
            StatementKind::Switch {
                reserve,
                on,
                cases,
                otherwise,
            } => {
                out.push_str("switch ");
                self.site(out, on, indent + 2, values);
                self.actions(out, reserve, indent + 2, values);
                for (label, arm) in cases {
                    let _ = write!(out, "{pad}case ");
                    self.site(out, label, indent + 2, values);
                    self.actions(out, arm, indent + 2, values);
                }
                out.push_str(&pad);
                match otherwise {
                    Otherwise::Default(arm) => {
                        out.push_str("default\n");
                        self.actions(out, arm, indent + 2, values);
                    }
                    Otherwise::Covered => out.push_str("covered\n"),
                    Otherwise::Unmatched => out.push_str("unmatched\n"),
                }
            }
            StatementKind::Leave => out.push_str("leave\n"),
            StatementKind::Give(None) => out.push_str("give\n"),
            StatementKind::Give(Some(value)) => {
                out.push_str("give ");
                self.site(out, value, indent + 2, values);
            }
            StatementKind::Publish {
                to,
                change: Change::Whole(value),
            } => {
                let root = to.root.map(|id| format!("#{id}")).unwrap_or_default();
                let _ = write!(out, "publish out{root} whole ");
                self.site(out, value, indent + 2, values);
                self.count_steps(&to.path);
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

    /// Count the typed forms in the plan of a typed statement. The dump shows none of it.
    fn count_statement_plan(&self, statement: &Statement) {
        let plan = statement.action();
        if !matches!(plan, StatementKind::Typed(_)) {
            self.action(&mut String::new(), statement, plan, 0, true);
        }
    }

    /// The same for the plans of a typed value.
    fn count_value_plans(&self, value: &Value) {
        let inside = |value: &Value| self.count_unshown(value);
        match value.result_op() {
            Some(ResultOp::Test(_, of) | ResultOp::Made(_, of) | ResultOp::Part(_, of)) => {
                inside(of);
            }
            Some(ResultOp::Error { message, code, .. }) => {
                inside(message);
                code.iter().for_each(|code| inside(code));
            }
            Some(ResultOp::Arrival(_) | ResultOp::Departure(_) | ResultOp::Recorded(_)) | None => {}
        }
        if let Some(of) = value.compare() {
            inside(&of.left);
            inside(&of.right);
        }
        if let Some(make) = value.make() {
            make.parts.iter().for_each(|(_, part)| inside(part));
            make.left_out.iter().for_each(|field| inside(&field.value));
        }
        if let Some(from) = value.enum_from() {
            inside(from);
        }
        match value.collection() {
            Some(Collection::Set(members)) => members.iter().for_each(inside),
            Some(Collection::Dict(entries)) => {
                for (key, entry) in entries {
                    inside(key);
                    inside(entry);
                }
            }
            Some(Collection::Each(each)) => {
                match &each.over {
                    Over::Range { from, to } => [from, to].into_iter().for_each(|end| inside(end)),
                    Over::Values { value, .. } => inside(value),
                }
                inside(&each.entry);
            }
            Some(Collection::Delta(properties)) => {
                properties.iter().for_each(|(_, from)| inside(from));
            }
            Some(Collection::Moves(moves)) => {
                for one in moves {
                    match one {
                        Move::Part(_, change) => inside(change),
                        Move::Element(position, change) => {
                            inside(position);
                            inside(change);
                        }
                        Move::Lost(parts) => inside(parts),
                    }
                }
            }
            Some(Collection::Published(Some(of)) | Collection::Invalidate(Some(of))) => inside(of),
            Some(
                Collection::Published(None)
                | Collection::Invalidate(None)
                | Collection::Received(_),
            )
            | None => {}
        }
        // A part and a member of one value share its indexes and keys.
        if let Some(member) = value.member() {
            inside(&member.of);
            self.count_steps(std::slice::from_ref(&member.step));
        } else if let Some(part) = value.part() {
            self.count_steps(&part.path);
        }
    }

    /// The same for the indexes and keys on the way to a part, which the dump does not
    /// show.
    fn count_steps(&self, path: &[Step]) {
        for step in path {
            if let Step::Position(value) | Step::Key(value) = step {
                self.count_unshown(value);
            }
        }
    }

    /// Count the typed forms in a value that the dump does not show.
    fn count_unshown(&self, value: &Value) {
        if self.typed.is_some() {
            self.site(&mut String::new(), value, 0, true);
        }
    }

    /// The callee of a call and the facts that hold for all its arguments.
    fn value_call(&self, out: &mut String, call: &Call) {
        out.push_str("call ");
        let _ = match &call.target {
            Ok(Target::Operation(id)) => {
                let row = id.get();
                write!(out, "core {}({})", row.name, row.parameters.join(", "))
            }
            Ok(Target::Function(module, declaration)) => {
                let module = &self.program.modules[*module];
                write!(
                    out,
                    "{}.{}",
                    module.path, module.declarations[*declaration].name
                )
            }
            Ok(Target::Anonymous(_)) => write!(out, "anonymous"),
            Err(open) => write!(out, "open {open:?}"),
        };
        match call.instance {
            Instance::Single => {}
            Instance::Made(index) => {
                let _ = write!(out, " instance {}", self.instance(index));
            }
            Instance::Missing(limit) => {
                let _ = write!(out, " missing {limit:?}");
            }
        }
        if call.exits {
            out.push_str(" exits");
        }
        if call.assigns {
            out.push_str(" assigns");
        }
        // A target takes the arguments in another order than they are
        // evaluated (EXPR-13, FN-18).
        if !call.order.iter().copied().eq(0..call.arguments.len()) {
            let _ = write!(out, " order {:?}", call.order);
        }
        if let Some((after, _, stop)) = &call.stop {
            let _ = write!(out, " stops after {after}: {stop:?}");
        }
        let _ = writeln!(out, " hold {:?}", call.hold(false));
    }

    /// Print a value in a node or a test, indenting its operands.
    pub(super) fn site(&self, out: &mut String, value: &Value, indent: usize, values: bool) {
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
            K::Element(of) => {
                let order = if of.index_first { " index first" } else { "" };
                let _ = writeln!(out, "element{order} {:?}", of.hold);
                child(out, &of.list);
                child(out, &of.index);
            }
            K::Format(Ok(plan)) => {
                let _ = writeln!(out, "format {:?}", plan.pattern);
                for argument in &plan.arguments {
                    child(out, &argument.value);
                }
            }
            K::Format(Err(failure)) => {
                let exits = if failure.exits { " exits" } else { "" };
                let _ = writeln!(out, "format {:?}{exits}", failure.reason);
            }
            K::Typed(_) => {
                if let Some(typed) = self.typed {
                    count(&typed.values, value_form(value));
                    self.count_value_plans(value);
                }
                out.push_str("typed\n");
            }
            K::Call(call) => {
                self.value_call(out, call);
                for argument in &call.arguments {
                    let _ = write!(out, "{pad}to {} {:?} ", argument.parameter, argument.pass);
                    for (set, flag) in [
                        (matches!(argument.source, Source::Default(_)), "default "),
                        (matches!(argument.source, Source::Null), "left out "),
                        (argument.last, "last "),
                        (argument.key, "key "),
                    ] {
                        if set {
                            out.push_str(flag);
                        }
                    }
                    self.site(out, &argument.value, indent + 2, true);
                }
            }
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
