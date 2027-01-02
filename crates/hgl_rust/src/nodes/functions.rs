//! FN-1, TST-4. Ordinary code shares the node handler expression writer.
use super::capabilities::{Capability, Within};
use super::repr::Repr;
use super::{Cycle, Defaults, Nested, Writer, indent};
use crate::{
    composites::OUTCOME,
    graphs::Piece,
    names::{self, ProgramNames},
    program::place,
};
use hgl_analyser::Type;
use hgl_lower::{
    Lowered,
    code::{Anonymous, Block, Function, Propagation, Raises, Value},
    instances::Instance,
    nodes::Local,
};
use std::fmt::Write as _;
use std::rc::Rc;

impl<'a> Writer<'a> {
    pub(super) fn ordinary(
        lowered: &'a Lowered<'a>,
        names: &'a ProgramNames,
        module: usize,
        bindings: &'a [Local],
    ) -> Self {
        Self {
            lowered,
            names,
            module,
            bindings,
            buffers: Default::default(),
            result: None,
            propagates: Default::default(),
            gives_result: false,
            node: None,
            arrives: false,
            inline_time: false,
            exits: false,
            clears: false,
            testing: false,
            nested: None,
            updated: None,
            starting: false,
            defaults: Default::default(),
            within: Within::Handler,
            wiring: false,
            cycle: Cycle::None,
            leaves: "Ok(())",
            locals: names::locals(bindings.iter().map(|l| l.name.as_str())),
            piece: Piece::default(),
            followed: Vec::new(),
        }
    }
}

/// OPS-12, GEN-16. Emit the specialised core expression in the caller's
/// crate so that a program comparison does not make core depend on that
/// crate. Bind both arguments before entering the expression's local scope.
pub(crate) fn boolean_equality(
    lowered: &Lowered,
    names: &ProgramNames,
    module: usize,
    function: &Function,
    arguments: &str,
) -> Piece {
    use hgl_lower::code::StatementKind;

    let mut writer = Writer::ordinary(lowered, names, module, &function.locals);
    if function.checks.is_empty()
        && function.parameters == 2
        && let [statement] = function.body.statements.as_slice()
        && let StatementKind::Give(Some(value)) = &statement.kind
    {
        let result = writer.value(value, 2);
        writer.piece.text = format!(
            "{{ let ({}, {}) = ({arguments}); {result} }}",
            writer.locals[0], writer.locals[1]
        );
        return writer.finish();
    }
    Piece::left_out(
        function.at,
        "a non-expression body of core Boolean equality",
    )
}

/// Write one concrete lowered value function, with its own failure sites.
pub(crate) fn function(
    lowered: &Lowered,
    names: &ProgramNames,
    function: &Function,
    instance: Option<&Instance>,
) -> Piece {
    let id = function.of.declaration;
    let home = names.home(id, instance);
    let mut writer = Writer::ordinary(lowered, names, home, &function.locals);
    let name = names.function(id, instance);
    let given = (
        function.result.as_ref(),
        function.propagates,
        function.raises,
    );
    let (params, result) = match writer.signature(function.parameters, given, &format!("`{name}`"))
    {
        Ok(signature) => signature,
        Err(what) => return Piece::left_out(function.at, what),
    };
    let mut text = format!(
        "#[allow(unused_parens, unused_braces)]\npub fn {name}({params}) -> ::std::result::Result<{result}, ::hgl_engine::Fault> {{\n"
    );
    // FN-20. Check bindings have their own numbering.
    if !function.checks.is_empty() {
        writer.bindings = &function.checked;
        writer.locals = names::locals(function.checked.iter().map(|l| l.name.as_str()));
        for check in &function.checks {
            let holds = writer.value(&check.holds, 1);
            let at = place(lowered, home, check.at);
            let message = format!("expect {}", check.written);
            let fault = format!(
                "::hgl_engine::Fault::new({:?}, {at}).with_message(&{message:?})",
                check.code
            );
            // ERR-5. A function that gives a `result` gives this as its failure.
            let raised = match function.raises {
                Raises::Fails => format!("Err({fault})"),
                Raises::GivesErr => format!("Ok({OUTCOME}::Err({fault}.into()))"),
            };
            let _ = writeln!(text, "    if !({holds}) {{ return {raised}; }}");
        }
        writer.bindings = &function.locals;
        writer.locals = names::locals(function.locals.iter().map(|l| l.name.as_str()));
    }
    writer.buffers.clear();
    let body = writer.block(&function.body, 1);
    text.push_str(&body);
    if function.result.is_none() {
        text.push_str("    Ok(())\n");
    }
    text.push_str("}\n");
    writer.piece.text = text;
    writer.finish()
}

/// FN-14, FN-17. The Rust closure of a value function written in place, for the crate of
/// `module`. Its parameters are those of the function and then what it captures. The text
/// around it is at `depth`, and has the count `defaults` too.
pub(super) fn anonymous(
    lowered: &Lowered,
    names: &ProgramNames,
    module: usize,
    function: &Anonymous,
    defaults: &Rc<Defaults>,
    depth: usize,
) -> Piece {
    let mut writer = Writer::ordinary(lowered, names, module, &function.locals);
    writer.defaults = Rc::clone(defaults);
    let given = (
        function.result.as_ref(),
        function.propagates,
        function.raises,
    );
    let (params, result) =
        match writer.signature(function.parameters, given, "an anonymous function") {
            Ok(signature) => signature,
            Err(what) => return Piece::left_out(function.at, what),
        };
    let mut body = writer.block(&function.body, depth + 1);
    if function.result.is_none() {
        let _ = writeln!(body, "{}Ok(())", indent(depth + 1));
    }
    writer.piece.text = format!(
        "|{params}| -> ::std::result::Result<{result}, ::hgl_engine::Fault> {{\n{body}{}}}",
        indent(depth)
    );
    writer.finish()
}

/// UNIT-13. The function that gives the value of a computed constant. The first call
/// works it out, and every call gives that one value, or the failure of working it out.
pub(crate) fn constant(lowered: &Lowered, names: &ProgramNames, constant: &Function) -> Piece {
    let id = constant.of.declaration;
    let mut writer = Writer::ordinary(lowered, names, id.0, &constant.locals);
    let name = names.function(id, None);
    let ty = constant.result.as_ref().expect("a constant has a type");
    let Some(repr) = writer.repr(ty) else {
        return Piece::left_out(
            constant.at,
            format!("the constant `{name}` of the type `{ty}`"),
        );
    };
    writer.result = Some(ty);
    let given = format!(
        "::std::result::Result<{}, ::hgl_engine::Fault>",
        repr.text()
    );
    let body = writer.block(&constant.body, 2);
    // UNIT-13, EXPR-7. Only a whole-value read needs its own list.
    let (result, read) = if matches!(ty, Type::List { .. }) {
        (
            format!(
                "::std::result::Result<&'static {}, ::hgl_engine::Fault>",
                repr.text()
            ),
            "as_ref().map_err(Clone::clone)",
        )
    } else {
        (given.clone(), "clone()")
    };
    // FN-3, CTRL-5. What it calls is none of what the graph that reads it first makes once.
    // `Names` keeps `HELD` from every local: a `let` cannot have the name of a static.
    writer.piece.text = format!(
        "#[allow(unused_parens, unused_braces)]\npub fn {name}() -> {result} {{\n    \
         static HELD: ::std::sync::OnceLock<{given}> = ::std::sync::OnceLock::new();\n    \
         let given = || -> {given} {{\n{body}    }};\n    \
         HELD.get_or_init(|| ::hgl_value_rules::once::apart(given)).{read}\n}}\n"
    );
    writer.finish()
}

/// TST-4. Return the expression together with its dependencies and refusals. `cycle` says
/// whether it stands where the time of a cycle has its name.
pub(crate) fn expression(
    lowered: &Lowered,
    names: &ProgramNames,
    module: usize,
    (locals, holds): (&[Local], &Value),
    cycle: Cycle,
) -> Piece {
    let mut writer = Writer::ordinary(lowered, names, module, locals);
    writer.cycle = cycle;
    writer.piece.text = writer.value(holds, 2);
    writer.finish()
}

/// The same, as a value of the type `ty` (TYPE-14, EXPR-5).
pub(crate) fn fitted(
    lowered: &Lowered,
    names: &ProgramNames,
    (module, locals): (usize, &[Local]),
    value: &Value,
    ty: &Type,
) -> Piece {
    let mut writer = Writer::ordinary(lowered, names, module, locals);
    let Some(repr) = Repr::of(lowered.program, ty) else {
        return Piece::left_out(value.at, format!("a value of the type `{ty}`"));
    };
    writer.piece.text = writer.fitted(value, Some(&repr), 2);
    writer.finish()
}

/// FN-3. An ordinary value that a graph works out as it is built, as one of the type `ty`
/// (TYPE-14, EXPR-5). It can use the store that the graph's wiring has (FN-9).
pub(crate) fn in_graph(
    lowered: &Lowered,
    names: &ProgramNames,
    (module, locals): (usize, &[Local]),
    value: &Value,
    ty: &hgl_analyser::Type,
) -> Piece {
    let mut writer = Writer::ordinary(lowered, names, module, locals);
    writer.wiring = true;
    let repr = Repr::of(lowered.program, ty);
    writer.piece.text = writer.fitted(value, repr.as_ref(), 2);
    writer.finish()
}

/// TST-4. A value of a test that holds a comparison of two traces, as one of the type `ty`.
/// `nested` writes the comparison. `wiring` says whether the value stands where a graph is
/// built, as [`in_graph`] has it.
pub(crate) fn comparing<'a>(
    lowered: &'a Lowered<'a>,
    names: &'a ProgramNames,
    (module, locals): (usize, &'a [Local]),
    (value, ty): (&Value, &Type),
    (wiring, depth): (bool, usize),
    nested: &'a mut Nested<'a>,
) -> Piece {
    let mut writer = Writer::ordinary(lowered, names, module, locals);
    let Some(repr) = Repr::of(lowered.program, ty) else {
        return Piece::left_out(value.at, format!("a value of the type `{ty}`"));
    };
    writer.testing = true;
    writer.wiring = wiring;
    writer.nested = Some(nested);
    writer.piece.text = writer.fitted(value, Some(&repr), depth);
    writer.finish()
}

/// FN-3. The same as [`in_graph`] for statements that a graph runs as it is built.
pub(crate) fn statements_in_graph(
    lowered: &Lowered,
    names: &ProgramNames,
    (module, locals): (usize, &[Local]),
    block: &Block,
    depth: usize,
) -> Piece {
    let mut writer = Writer::ordinary(lowered, names, module, locals);
    writer.wiring = true;
    writer.piece.text = writer.block(block, depth);
    writer.finish()
}

/// Ordinary code of a test that can hold statements of the test itself.
#[derive(Clone, Copy)]
pub(crate) enum Code<'a> {
    /// TST-3. Its ordinary statements.
    Block(&'a Block),
    /// TST-4. The condition of an assertion, or an option of a comparison in one.
    Condition(&'a Value),
}

/// TST-3. The ordinary code `code` of a test of `module`, whose locals are `locals`.
/// `nested` writes what is the test's own inside it.
pub(crate) fn test_code<'a>(
    lowered: &'a Lowered<'a>,
    names: &'a ProgramNames,
    (module, locals): (usize, &'a [Local]),
    code: Code<'_>,
    depth: usize,
    nested: &'a mut Nested<'a>,
) -> Piece {
    let mut writer = Writer::ordinary(lowered, names, module, locals);
    writer.testing = true;
    writer.nested = Some(nested);
    writer.piece.text = match code {
        Code::Block(block) => writer.block(block, depth),
        Code::Condition(holds) => writer.value(holds, depth),
    };
    writer.finish()
}

impl<'a> Writer<'a> {
    /// The Rust parameters and result of the function that a message calls `name`, which
    /// takes the first `count` locals. What it gives decides how its `return` and its
    /// failures are written (ERR-5). Where one is not written, what that is.
    fn signature(
        &mut self,
        count: usize,
        (result, propagates, raises): (Option<&'a Type>, Propagation, Raises),
        name: &str,
    ) -> Result<(String, String), String> {
        let parameters = self.parameters(count, name)?;
        let Some(ty) = result else {
            return Ok((parameters, "()".to_owned()));
        };
        let Some(repr) = self.repr(ty) else {
            return Err(format!("the result type `{ty}` of {name}"));
        };
        self.result = Some(ty);
        self.propagates = propagates;
        self.gives_result = raises == Raises::GivesErr;
        Ok((parameters, repr.text()))
    }

    /// The Rust parameters for the first `count` locals, of the function that a message
    /// calls `name`. Where one is not written, what that is.
    fn parameters(&self, count: usize, name: &str) -> Result<String, String> {
        if self.bindings.len() < count {
            return Err("a value function with incomplete parameter bindings".to_owned());
        }
        let mut params = Vec::with_capacity(count);
        for (binding, local) in self.bindings.iter().zip(&self.locals).take(count) {
            // TIME-8. A capability is lent for the call.
            let ty = match Capability::of(self.lowered.program, &binding.ty) {
                Some(kind) => kind.parameter().to_string(),
                None => match self.repr(&binding.ty) {
                    Some(repr) => repr.text(),
                    None => {
                        return Err(format!("the parameter type `{}` of {name}", binding.ty));
                    }
                },
            };
            params.push(format!("mut {local}: {ty}"));
        }
        Ok(params.join(", "))
    }

    pub(super) fn finish(mut self) -> Piece {
        if self.piece.fails {
            self.piece.engine.insert("Fault");
        }
        if self.piece.fails || self.piece.text.contains("crate::at(") {
            self.piece.engine.insert("Place");
        }
        self.piece
    }
}
