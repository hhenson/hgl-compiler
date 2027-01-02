//! The Rust transpiler's table of core's native functions (NATIVE-1) and the
//! Rust for a node of a lifted call (FN-6).

use hgl_analyser::{
    Argument, ConstantValue, Declaration, DeclarationKind, Program, Scalar, Signature, Type,
};
use hgl_lower::operations::OperationId;
use hgl_lower::simple::Simple;

mod later;
mod numbers;
mod temporal;
mod tenors;
mod text;

pub(crate) use temporal::property;

/// The policy argument a candidate takes (NUM-3, NUM-12, OPS-7, OPS-8).
/// An argument with no known member cannot select a Rust body.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Policy<'a> {
    /// The candidate has no policy parameter.
    None,
    /// The supplied member of `ZeroPolicy`, if known.
    Zero(Option<&'a str>),
    /// The supplied member of `InvalidPolicy`, if known.
    Invalid(Option<&'a str>),
}

/// A native body for one set of declared types and one policy.
#[derive(Debug)]
pub(crate) struct Native {
    /// The name of the function in core.
    pub(crate) name: &'static str,
    /// The declared HGL parameter types, in their canonical spelling.
    pub(crate) parameters: &'static [&'static str],
    /// The declared HGL result type, which can itself be a `result`.
    pub(crate) result: &'static str,
    /// The policy this Rust body implements.
    pub(crate) policy: Policy<'static>,
    /// The Rust expression, over the parameters by their names in core, or by [`Self::operands`].
    pub(crate) rust: &'static str,
    /// What `rust` calls its operands, in the order of the parameters. Empty where that is
    /// their names in the pinned core. A body ahead of the pin has its own (NATIVE-7).
    pub(crate) operands: &'static [&'static str],
    /// True when the Rust expression can raise an execution failure.
    pub(crate) fails: bool,
}

impl Native {
    /// A body with no policy or escaping failure.
    const fn new(
        name: &'static str,
        parameters: &'static [&'static str],
        result: &'static str,
        rust: &'static str,
    ) -> Self {
        Self {
            name,
            parameters,
            result,
            policy: Policy::None,
            rust,
            operands: &[],
            fails: false,
        }
    }

    /// A body whose Rust calls its operands by these names, whatever core calls them.
    const fn over(mut self, operands: &'static [&'static str]) -> Self {
        self.operands = operands;
        self
    }

    /// What `rust` calls the parameter at `slot`, which is `declared` in core.
    pub(crate) fn operand<'a>(&self, slot: usize, declared: &'a str) -> &'a str {
        self.operands.get(slot).copied().unwrap_or(declared)
    }

    /// A body for the given member of a policy enumeration.
    const fn with_policy(mut self, policy: Policy<'static>) -> Self {
        self.policy = policy;
        self
    }

    /// A body whose Rust returns `Result<_, hgl_value_rules::Fault>` for an
    /// escaping failure. This is independent of HGL's `result<T, error>`.
    const fn raises(mut self) -> Self {
        self.fails = true;
        self
    }

    /// NUM-11. Compare in the original numeric types, including mixed pairs.
    pub(crate) fn tolerance_body(&self) -> &'static str {
        match self.parameters {
            ["i64", "i64", ..] => "hgl_value_rules::compare::eq_i64",
            ["f64", "f64", ..] => "hgl_value_rules::compare::eq_f64",
            _ => "hgl_value_rules::compare::eq_i64_f64",
        }
    }

    /// ERR-15. Whether a failure is a value of its result, `result<T, error>`.
    pub(crate) fn gives_result(&self) -> bool {
        self.result.starts_with("result<")
    }

    /// Whether `rust` names the crate `hgl_value_rules`.
    pub(crate) fn uses_rules(&self) -> bool {
        self.rust.contains("hgl_value_rules::")
    }
}

/// Every family contributes its written bodies to the same lookup.
const WRITTEN: &[&[Native]] = &[
    numbers::WRITTEN,
    text::WRITTEN,
    temporal::WRITTEN,
    tenors::WRITTEN,
    later::WRITTEN,
    temporal::AHEAD,
];

/// An unwritten declaration's signature and why it waits.
#[cfg(test)]
type Deferred = (&'static str, &'static str);

/// The signature of a declaration that is written outside the table, and where.
#[cfg(test)]
type Elsewhere = (&'static str, &'static str);

/// What the text of a node names of the engine without a path.
pub(crate) const ENGINE: [&str; 8] = [
    "Cx", "Fault", "In", "NodeDesc", "Out", "Piece", "Place", "stored",
];

/// One operand of a lifted call.
pub(crate) struct Given<'a> {
    /// The name that the Rust body uses for it ([`Native::operand`]): the
    /// parameter's in core, or the body's own, as `since` for `elapsed`.
    pub(crate) name: &'a str,
    /// Its Rust type.
    pub(crate) ty: &'static str,
    /// The Rust that stands in the call.
    pub(crate) from: String,
}

/// The operands of a lifted call.
#[derive(Default)]
pub(crate) struct Node<'a> {
    /// The connections, in the order of the parameters. All of them are active.
    pub(crate) inputs: Vec<Given<'a>>,
    /// The ordinary value, which is the node's configuration.
    pub(crate) constant: Option<Given<'a>>,
}

impl Node<'_> {
    /// `part` of each input, as a tuple. One alone has its comma too.
    fn tuple(&self, part: impl Fn(&Given) -> String) -> String {
        let parts: Vec<_> = self.inputs.iter().map(part).collect();
        let comma = if parts.len() == 1 { "," } else { "" };
        format!("({}{comma})", parts.join(", "))
    }

    /// FN-3, FN-6: all modules use the same native table. Its row identifies
    /// the candidate and policy. The scalar parameter distinguishes x - k
    /// from k - x even when their inputs and configuration match.
    pub(crate) fn wired(&self, node: &str, row: usize) -> String {
        let constant = self.constant.as_ref();
        let parameter = constant.map_or("", |constant| constant.name);
        let constant = constant.map_or("()", |constant| constant.from.as_str());
        let wires = self.tuple(|input| input.from.clone());
        if self
            .constant
            .as_ref()
            .is_some_and(|arg| arg.ty == crate::graphs::STR)
        {
            let wire = &self.inputs[0].from;
            return format!(
                "{{ let settings_value = {constant}; wiring.value_call::<{node}, _, _>(\"native:{row}:{parameter}\", settings_value.clone(), {wires}, [{wire}.node()], settings_value) }}"
            );
        }
        format!("wiring.lifted::<{node}>(({row}, {parameter:?}), {constant}, {wires})")
    }

    /// The type `node`, whose value is that of `native`. It fails as the call at
    /// `place`, the Rust of a place, does (ERR-17.5).
    pub(crate) fn text(&self, native: &Native, result: &str, node: &str, place: &str) -> String {
        let (unread, constant, ty) = match &self.constant {
            None => ("()", "()".to_string(), "()"),
            Some(Given {
                name,
                ty: crate::graphs::STR,
                ..
            }) => ("_", name.to_string(), crate::graphs::STR),
            Some(Given { name, ty, .. }) => ("_", format!("&{name}"), *ty),
        };
        let names = self.tuple(|input| input.name.to_string());
        let types = self.tuple(|input| input.ty.to_string());
        let views = self.tuple(|input| format!("In<'_, {}>", input.ty));
        // FN-11: it gives nothing until each is valid.
        let valid = self.inputs.iter().map(|Given { name, ty, .. }| {
            if *ty == crate::graphs::STR {
                format!("let Some({name}) = {name}.value().cloned()")
            } else {
                format!("let Some(&{name}) = {name}.value()")
            }
        });
        let valid = valid.collect::<Vec<_>>().join(" && ");
        let (hgl, rust) = (native.name, native.rust);
        let failure = if native.fails {
            "                let result = result.map_err(|fault| crate::failed(fault, Self::DESC.at))?;\n"
        } else {
            ""
        };
        let conversion = if native.result == "str" {
            "                let result = ::hgl_engine::types::Str::from(result);\n"
        } else {
            ""
        };
        let clone = if ty == crate::graphs::STR {
            format!("                let {constant} = {constant}.clone();\n")
        } else {
            String::new()
        };
        // FN-6: the result is written each time, an equal one too.
        format!(
            "    stored! {{
        struct {node} {{}}
    }}
    impl Piece for {node} {{
        const DESC: &'static NodeDesc = &NodeDesc {{
            name: {hgl:?},
            at: {place},
        }};
        type Consts = {ty};
        type In = {types};
        type Out = {result};

        fn init({unread}: &{ty}) -> Result<Self, Fault> {{
            Ok(Self {{}})
        }}

        fn run(
            &mut self,
            {constant}: &{ty},
            {names}: {views},
            out: &mut Out<'_, {result}>,
            _: &mut Cx<'_>,
        ) -> Result<(), Fault> {{
            if {valid} {{
{clone}                let result = {rust};
{failure}{conversion}                out.write(result);
            }}
            Ok(())
        }}
    }}

"
        )
    }
}

/// OPS-12. Core's ordered same-type equality compares the outcome of
/// `compare_` with equivalent. Native Boolean order gives scalar equality.
pub(crate) static BOOL_EQUAL: Native = Native::new("eq_", &["bool", "bool"], "bool", "lhs == rhs");

/// A distinct wiring key after the operation bodies.
pub(crate) fn boolean_equality_row() -> usize {
    WRITTEN.iter().map(|family| family.len()).sum()
}

/// OPS-12, GEN-16. Only core's native comparison lets Rust compare the
/// operands directly. The instance records the answer in the caller's scope.
pub(crate) fn native_boolean_equality(
    lowered: &hgl_lower::Lowered,
    in_core: bool,
    declared: &Declaration,
    generics: &[Argument],
    position: Option<usize>,
) -> bool {
    use hgl_analyser::instance_set::AnswerKey;

    if !boolean_equality(in_core, declared, generics) {
        return false;
    }
    let Some(instance) = position.and_then(|i| lowered.instances.at(i)) else {
        return false;
    };
    matches!(instance.key().answers.as_slice(),
        [AnswerKey::Candidate { declaration: (module, declaration), .. }]
        if lowered.operations.get(*module, *declaration)
            .is_some_and(|operation| operation.get().name == "compare_"))
}

/// Core's ordered equality instantiated for two Booleans.
pub(crate) fn boolean_equality(
    in_core: bool,
    declared: &Declaration,
    generics: &[Argument],
) -> bool {
    in_core
        && declared.name == "eq_"
        && matches!(declared.kind, DeclarationKind::Implementation(..))
        && matches!(generics, [Argument::Type(Type::Scalar(Scalar::Bool))])
}

/// NUM-3, NUM-12, OPS-7, OPS-8. A policy member selects the Rust body.
fn policy<'a>(
    signature: &'a Signature,
    arguments: &'a [Argument],
) -> Option<(&'a str, Option<&'a str>, Policy<'a>)> {
    signature
        .generics
        .iter()
        .zip(arguments)
        .find_map(|(generic, argument)| {
            let member = match argument {
                Argument::Constant(constant) => match &constant.value {
                    ConstantValue::Member(member) => Some(&*member.name),
                    _ => None,
                },
                _ => None,
            };
            match generic.name.as_str() {
                "zero" => Some(("zero", member, Policy::Zero(member))),
                "invalid" => Some(("invalid", member, Policy::Invalid(member))),
                _ => None,
            }
        })
}

/// The Rust bodies of a checked operation (NATIVE-7). Number before
/// filtering so that all calls agree on the wiring key (FN-3).
pub(crate) fn candidates(id: OperationId) -> impl Iterator<Item = (usize, &'static Native)> {
    let row = id.get();
    WRITTEN
        .iter()
        .copied()
        .flatten()
        .enumerate()
        .filter(move |(_, native)| {
            (native.name, native.parameters, Some(native.result))
                == (row.name, row.parameters, row.result)
        })
}

/// Select a body for a checked operation. A refusal carries the unsupported
/// policy option when the table has bodies for the operation (NATIVE-7).
pub(crate) fn resolve(
    program: &Program,
    id: OperationId,
    signature: &Signature,
    arguments: &[Argument],
) -> Result<(usize, &'static Native), Option<String>> {
    // OPS-3. Only the concrete core outcome uses this enum equality.
    if id.get().name == "eq_"
        && id.get().parameters == ["T", "T"]
        && matches!(arguments, [Argument::Type(ty)] if crate::graphs::scalar_type(program, ty) == Some(crate::graphs::CMP))
    {
        return Ok((boolean_equality_row() + 1, &BOOL_EQUAL));
    }
    let mut bodies = candidates(id).peekable();
    if bodies.peek().is_none() {
        return Err(None);
    }
    let policy = policy(signature, arguments);
    let selected = policy.map_or(Policy::None, |(_, _, selected)| selected);
    bodies
        .find(|(_, body)| body.policy == selected)
        .ok_or_else(|| {
            policy.map(|(option, member, _)| match member {
                Some(member) => format!("`{option}: .{member}`"),
                None => format!("a `{option}` that is not known"),
            })
        })
}

/// COLL-1. Whether `id` is the `len` of a list, a set or a dictionary, which has no
/// row here: an input is counted where it is held (`nodes::lists`).
pub(crate) fn is_length(id: OperationId) -> bool {
    let row = id.get();
    let collections: [&[&str]; 3] = [&["list<T>"], &["set<T>"], &["dict<K, V>"]];
    match row.name {
        "len" => collections.contains(&row.parameters),
        "_list_len" | "_set_len" | "_dict_len" => true,
        _ => false,
    }
}

/// OUT-1. Whether `id` is `write`, which gives nothing and so has no row here
/// (`nodes::texts`, `graphs::texts`).
pub(crate) fn is_write(id: OperationId) -> bool {
    id.get().name == "write" && id.get().parameters == ["str", "Stream", "bool"]
}

/// COLL-2, COLL-3, CORE-11. The private set lookup and both `has` candidates
/// use the same value and input paths in `nodes::keyed`.
pub(crate) fn is_membership(id: OperationId) -> bool {
    let row = id.get();
    match row.name {
        "has" => row.parameters == ["dict<K, V>", "K"] || row.parameters == ["set<T>", "T"],
        "_set_has" => row.parameters == ["set<T>", "T"],
        _ => false,
    }
}

/// IDX-4. Whether `id` is core's read of a dictionary that gives a `result`: `get`, or the
/// private function that core calls for it. `nodes::keyed` writes it.
pub(crate) fn is_dictionary_get(id: OperationId) -> bool {
    let row = id.get();
    matches!(row.name, "get" | "_dict_get") && row.parameters == ["dict<K, T>", "K"]
}

/// A core native that changes the collection in its first argument, a `var` place
/// (FN-15). `nodes::changes` writes each.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mutation {
    /// `append` (LIST-1).
    Append,
    /// `extend` (LIST-2).
    Extend,
    /// `remove` of a dictionary or of a set (COLL-4).
    Remove,
    /// The private `_set_insert` (COLL-8).
    Insert,
}

/// What the native `id` does to its first argument. `None` for any other one.
pub(crate) fn mutation(id: OperationId) -> Option<Mutation> {
    let row = id.get();
    Some(match (row.name, row.parameters) {
        ("append", ["list<V>", "V"]) => Mutation::Append,
        ("extend", ["list<V>", "list<V>"]) => Mutation::Extend,
        ("remove", ["dict<K, V>", "K"] | ["set<T>", "T"]) => Mutation::Remove,
        ("_set_insert", ["set<T>", "T"]) => Mutation::Insert,
        _ => return None,
    })
}

/// SET-1. Whether `id` gives the keys of a dictionary, in value code or of a connection.
pub(crate) fn is_keys(id: OperationId) -> bool {
    let row = id.get();
    matches!(row.name, "keys" | "_dict_keys") && row.parameters == ["dict<K, V>"]
}

/// OPS-2. Whether `id` is core's structural `==`, called for two values of `ty`. It has
/// no row here: the parts of the two are compared (`nodes::ordinary`). That of two
/// `CmpResult` is a scalar's ([`resolve`]).
pub(crate) fn is_structural(program: &Program, id: OperationId, ty: &Type) -> bool {
    let row = id.get();
    row.name == "eq_"
        && row.parameters == ["T", "T"]
        && crate::graphs::scalar_type(program, ty) != Some(crate::graphs::CMP)
}

/// NUM-11. Both signs of numeric zero are the default tolerance.
pub(crate) fn zero_tolerance(literal: Option<Simple>) -> bool {
    matches!(literal, Some(Simple::Float(0.0) | Simple::Int(0)))
}

/// NUM-4, NUM-11. Numeric equality bodies implement the zero defaults.
pub(crate) fn is_tolerance(parameter: &str) -> bool {
    matches!(parameter, "abs" | "rel")
}

// In the folder of unit tests, which a build that tests another crate does not read (#4992).
#[cfg(test)]
#[path = "tests/natives.rs"]
mod tests;
