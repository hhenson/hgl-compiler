//! The candidates of core that the target writes itself, and the node of a lifted
//! call of one (FN-6). Part of the hgl-rust transpiler: `graphs` finds the entry of
//! a call and says what its operands are, and the text of the node is made here.
//!
//! `x * y` over connections calls `mul_`, which core declares with no body
//! (NATIVE-1) in `native/scalar_operators.hgl`. The arithmetic is that of
//! `hgl_value_rules`, or Rust's own operator where that has the same result: the
//! head of that crate says for which. A test holds each entry to its declaration
//! there. Slice R2.5 of `docs/design/hgl-rust/PLAN.md` replaces this table by the
//! checked list of N4a.

use hgl_analyser::{Scalar, Type};

use Scalar::{F64, I64};

/// One native candidate, for one policy of its divisor.
#[derive(Debug)]
pub(crate) struct Native {
    /// Its name in core.
    pub(crate) name: &'static str,
    /// The types of its parameters. With the name they say which candidate it is.
    pub(crate) parameters: &'static [Scalar],
    /// The member of core's `ZeroPolicy` that `rust` has (NUM-3, NUM-12). `None`
    /// for a candidate with no such argument.
    pub(crate) zero: Option<&'static str>,
    /// The type of its result.
    pub(crate) result: Scalar,
    /// The Rust, over the candidate's parameters by their names in core.
    pub(crate) rust: &'static str,
}

impl Native {
    /// Whether `rust` is a `Result`, whose error is a `hgl_value_rules::Fault`.
    /// Only what gives an `i64` can fail (NUM-2, NUM-3).
    pub(crate) fn fails(&self) -> bool {
        self.result == I64
    }

    /// Whether `rust` names the crate `hgl_value_rules`.
    pub(crate) fn uses_rules(&self) -> bool {
        self.rust.contains("hgl_value_rules::")
    }
}

/// What the text of a node names of the engine without a path.
pub(crate) const ENGINE: [&str; 8] = [
    "Cx", "Fault", "In", "NodeDesc", "Out", "Piece", "Place", "stored",
];

/// One operand of a lifted call.
pub(crate) struct Given<'a> {
    /// The parameter's name in core.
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

    /// The call that wires a node of the type `node`.
    pub(crate) fn wired(&self, node: &str) -> String {
        let constant = self.constant.as_ref();
        let constant = constant.map_or("()", |constant| constant.from.as_str());
        let wires = self.tuple(|input| input.from.clone());
        format!("wiring.node::<{node}>({constant}, {wires})")
    }

    /// The type `node`, whose value is that of `native`. It fails as the call at
    /// `place`, the Rust of a place, does (ERR-17.5).
    pub(crate) fn text(&self, native: &Native, node: &str, place: &str) -> String {
        let (unread, constant, ty) = match &self.constant {
            None => ("()", "()".to_string(), "()"),
            Some(Given { name, ty, .. }) => ("_", format!("&{name}"), *ty),
        };
        let names = self.tuple(|input| input.name.to_string());
        let types = self.tuple(|input| input.ty.to_string());
        let views = self.tuple(|input| format!("In<'_, {}>", input.ty));
        // FN-11: it gives nothing until each is valid.
        let valid = self
            .inputs
            .iter()
            .map(|Given { name, .. }| format!("let Some(&{name}) = {name}.value()"));
        let valid = valid.collect::<Vec<_>>().join(" && ");
        let (hgl, rust) = (native.name, native.rust);
        // Rust has HGL's word for it.
        let result = Type::Scalar(native.result);
        let failure = if native.fails() {
            "                let result = result.map_err(|fault| crate::failed(fault, Self::DESC.at))?;\n"
        } else {
            ""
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
                let result = {rust};
{failure}                out.write(result);
            }}
            Ok(())
        }}
    }}

"
        )
    }
}

/// The entry of the candidate `name` of core whose parameters are of the types
/// `parameters`. Its `zero` is not looked at.
pub(crate) fn find<'a>(
    name: &str,
    parameters: impl Iterator<Item = &'a Type> + Clone,
) -> Option<&'static Native> {
    NATIVES.iter().find(|native| {
        let types = native.parameters.iter().map(|scalar| Type::Scalar(*scalar));
        native.name == name && parameters.clone().cloned().eq(types)
    })
}

/// An entry with no divisor.
const fn plain(
    name: &'static str,
    parameters: &'static [Scalar],
    result: Scalar,
    rust: &'static str,
) -> Native {
    Native {
        name,
        parameters,
        zero: None,
        result,
        rust,
    }
}

/// An entry with a divisor, for the policy `zero`.
const fn divides(
    name: &'static str,
    parameters: &'static [Scalar],
    zero: &'static str,
    result: Scalar,
    rust: &'static str,
) -> Native {
    Native {
        zero: Some(zero),
        ..plain(name, parameters, result, rust)
    }
}

/// Every candidate that is written. Of a mixed pair the `i64` becomes the nearest
/// `f64` first (NUM-1). Where core has no native for a pair, as for an `f64` and an
/// `i64` in `+`, its candidate is written in HGL and is not here.
#[rustfmt::skip]
pub(crate) const NATIVES: &[Native] = &[
    plain("add_", &[I64, I64], I64, "hgl_value_rules::add(lhs, rhs)"),
    plain("add_", &[F64, F64], F64, "lhs + rhs"),
    plain("add_", &[I64, F64], F64, "lhs as f64 + rhs"),
    plain("sub_", &[I64, I64], I64, "hgl_value_rules::subtract(lhs, rhs)"),
    plain("sub_", &[F64, F64], F64, "lhs - rhs"),
    plain("sub_", &[I64, F64], F64, "lhs as f64 - rhs"),
    plain("sub_", &[F64, I64], F64, "lhs - rhs as f64"),
    plain("mul_", &[I64, I64], I64, "hgl_value_rules::multiply(lhs, rhs)"),
    plain("mul_", &[F64, F64], F64, "lhs * rhs"),
    plain("mul_", &[I64, F64], F64, "lhs as f64 * rhs"),
    plain("neg_", &[I64], I64, "hgl_value_rules::negate(value)"),
    plain("neg_", &[F64], F64, "-value"),
    divides("div_", &[I64, I64], "ieee", F64, "hgl_value_rules::divide(lhs, rhs)"),
    divides("div_", &[F64, F64], "ieee", F64, "lhs / rhs"),
    divides("div_", &[I64, F64], "ieee", F64, "lhs as f64 / rhs"),
    divides("div_", &[F64, I64], "ieee", F64, "lhs / rhs as f64"),
    divides("floordiv_", &[I64, I64], "fail", I64, "hgl_value_rules::floor_divide(lhs, rhs)"),
    divides("floordiv_", &[F64, F64], "ieee", F64, "hgl_value_rules::floor_divide_f64(lhs, rhs)"),
    divides("floordiv_", &[I64, F64], "ieee", F64, "hgl_value_rules::floor_divide_f64(lhs as f64, rhs)"),
    divides("floordiv_", &[F64, I64], "ieee", F64, "hgl_value_rules::floor_divide_f64(lhs, rhs as f64)"),
    divides("mod_", &[I64, I64], "fail", I64, "hgl_value_rules::modulo(lhs, rhs)"),
    divides("mod_", &[F64, F64], "ieee", F64, "hgl_value_rules::modulo_f64(lhs, rhs)"),
    divides("mod_", &[I64, F64], "ieee", F64, "hgl_value_rules::modulo_f64(lhs as f64, rhs)"),
    divides("mod_", &[F64, I64], "ieee", F64, "hgl_value_rules::modulo_f64(lhs, rhs as f64)"),
];

#[cfg(test)]
#[path = "natives_tests.rs"]
mod tests;
