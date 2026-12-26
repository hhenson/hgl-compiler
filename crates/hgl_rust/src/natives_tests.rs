//! The table of [`super::NATIVES`] against core, and the node of a lifted call as
//! text. `crates/hgl_rust_driver` compiles and runs such nodes with Cargo.

use super::{
    Native, Policy, later,
    numbers::{self, WRITTEN as NATIVES},
    temporal, tenors, text,
};
use crate::program::FAILED;
use crate::tests::{module, written};

/// The declaration of the candidate of `native`, as core writes it.
fn declaration(native: &Native) -> String {
    let zero = match native.policy {
        Policy::Zero(zero) => zero,
        _ => None,
    };
    let zero = zero.map(|zero| format!("<const zero: ZeroPolicy = .{zero}>"));
    let names: &[&str] = match native.parameters.len() {
        1 => &["value"],
        _ => &["lhs", "rhs"],
    };
    let parameters = names.iter().zip(native.parameters);
    let parameters = parameters.map(|(name, ty)| format!("{name}: {}", ty));
    format!(
        "native impl const fn {}{}({}) -> {}",
        native.name,
        zero.unwrap_or_default(),
        parameters.collect::<Vec<_>>().join(", "),
        native.result,
    )
}

/// NATIVE-1: every entry is a native candidate of core, with the default policy it
/// declares, and core has no other of these names over `i64` and `f64` alone. The
/// other policies of one candidate stand in its `requires`, and `.error` is that of
/// a candidate with no default.
#[test]
fn every_entry_is_a_native_candidate_of_core() {
    for rows in [
        numbers::DEFERRED,
        text::DEFERRED,
        temporal::DEFERRED,
        tenors::DEFERRED,
        later::DEFERRED,
    ] {
        assert!(rows.iter().all(|(_, reason)| !reason.is_empty()));
    }
    let mut files = hgl_analyser::CORE_FILES.iter();
    let core = files.find(|(name, _)| name.ends_with("native/scalar_operators.hgl"));
    let (_, core) = core.unwrap();
    // A declaration that core writes over more lines is one line here.
    let core = core.replace("(\n    ", "(").replace(",\n    ", ", ");
    let core = core.replace(",\n)", ")");
    let ours = |line: &&str| {
        let Some(rest) = line.strip_prefix("native impl const fn ") else {
            return false;
        };
        let name = rest.split(['<', '(']).next().unwrap();
        let types = rest
            .split_once('(')
            .unwrap()
            .1
            .split(") -> ")
            .next()
            .unwrap();
        let numbers = types.split(", ").all(|parameter| {
            let ty = parameter.split(": ").nth(1);
            ["i64", "f64"].map(Some).contains(&ty)
        });
        let no_default = rest.contains("ZeroPolicy>");
        NATIVES.iter().any(|native| native.name == name) && numbers && !no_default
    };
    let mut declared: Vec<_> = core.lines().filter(ours).map(str::to_string).collect();
    let mut entries: Vec<_> = NATIVES.iter().map(declaration).collect();
    declared.sort();
    entries.sort();
    assert_eq!(entries, declared);
    assert_eq!(entries.len(), 24);
    // The Rust names each parameter, and makes an `i64` beside an `f64` one (NUM-1).
    for native in NATIVES {
        let mixed = native.parameters.contains(&"i64") && native.parameters.contains(&"f64");
        assert_eq!(native.rust.contains(" as f64"), mixed, "{native:?}");
    }
}

/// FN-6, FN-11: the node of `x * y + 1`, whole. Each has every connection as an
/// active input, and the literal as its `const`. A failure is at the call (ERR-17.5).
#[test]
fn a_lifted_call_is_a_node() {
    let (text, said) = module("module m\n\nfn more(x: i64, y: i64) -> i64 => x * y + 1\n");
    assert_eq!(said, [""; 0]);
    let expected = "
fn more(wiring: &mut Wiring, x: Wire<i64>, y: Wire<i64>) -> Wire<i64> {
    stored! {
        struct Mul0 {}
    }
    impl Piece for Mul0 {
        const DESC: &'static NodeDesc = &NodeDesc {
            name: \"mul_\",
            at: crate::at(3),
        };
        type Consts = ();
        type In = (i64, i64);
        type Out = i64;

        fn init((): &()) -> Result<Self, Fault> {
            Ok(Self {})
        }

        fn run(
            &mut self,
            (): &(),
            (lhs, rhs): (In<'_, i64>, In<'_, i64>),
            out: &mut Out<'_, i64>,
            _: &mut Cx<'_>,
        ) -> Result<(), Fault> {
            if let Some(&lhs) = lhs.value() && let Some(&rhs) = rhs.value() {
                let result = hgl_value_rules::multiply(lhs, rhs);
                let result = result.map_err(|fault| crate::failed(fault, Self::DESC.at))?;
                out.write(result);
            }
            Ok(())
        }
    }

    stored! {
        struct Add1 {}
    }
    impl Piece for Add1 {
        const DESC: &'static NodeDesc = &NodeDesc {
            name: \"add_\",
            at: crate::at(3),
        };
        type Consts = i64;
        type In = (i64,);
        type Out = i64;

        fn init(_: &i64) -> Result<Self, Fault> {
            Ok(Self {})
        }

        fn run(
            &mut self,
            &rhs: &i64,
            (lhs,): (In<'_, i64>,),
            out: &mut Out<'_, i64>,
            _: &mut Cx<'_>,
        ) -> Result<(), Fault> {
            if let Some(&lhs) = lhs.value() {
                let result = hgl_value_rules::add(lhs, rhs);
                let result = result.map_err(|fault| crate::failed(fault, Self::DESC.at))?;
                out.write(result);
            }
            Ok(())
        }
    }

    let temp0 = wiring.node::<Mul0>((), (x, y));
    wiring.node::<Add1>(1, (temp0,))
}
";
    assert!(text.ends_with(expected), "{text}");
    assert!(text.contains(FAILED));
}

/// ERR-17.3, ERR-17.5, RUN-5: a lifted arithmetic fault uses the symbol's
/// line or the called name's line, including when the operands span lines.
#[test]
fn lifted_faults_use_the_operator_or_called_name() {
    let (text, said) = module(
        "module m

fn sum(a: i64, b: i64) -> i64 {
    return a * 1
        + b
}
fn negate(x: i64) -> i64 => -
    x
fn named(x: i64) -> i64 => add_(
    x, 1)
",
    );
    assert_eq!(said, [""; 0]);
    let places = text
        .lines()
        .map(str::trim)
        .filter(|line| line.starts_with("at: crate::at("));
    assert_eq!(
        places.collect::<Vec<_>>(),
        [
            "at: crate::at(4),",
            "at: crate::at(5),",
            "at: crate::at(7),",
            "at: crate::at(9),"
        ]
    );
}

/// Two calls in the source are two types, also where they are equal and on one line.
/// A loop wires one type in each pass. An operand stands at its parameter, whichever
/// of the two is the connection and in whatever order they are written (EXPR-2).
#[test]
fn a_place_in_the_source_is_one_type() {
    let (text, said) = module(
        "module m
fn twice(x: i64, y: i64) -> i64 => (x + y) + (x + y)
fn looped(x: i64, const n: i64) -> i64 {
    var last = x
    for k in 0..<n { last = (last + k) - (k - last) }
    return last
}
fn swapped(x: i64, y: f64) -> i64 {
    let a = sub_(rhs: x, lhs: y)
    let b = sub_(rhs: x, lhs: 5)
    x * 2
    return x
}
",
    );
    assert_eq!(said, [""; 0]);
    assert_eq!(text.matches("stored! {").count(), 3 + 3 + 3);
    let wired = text.lines().filter(|line| line.contains("wiring.node::<"));
    assert_eq!(
        wired.map(str::trim).collect::<Vec<_>>(),
        [
            "let temp0 = wiring.node::<Add0>((), (x, y));",
            "let temp1 = wiring.node::<Add1>((), (x, y));",
            "wiring.node::<Add2>((), (temp0, temp1))",
            "let temp0 = wiring.node::<Add0>(k, (last,));",
            "let temp1 = wiring.node::<Sub1>(k, (last,));",
            "last = wiring.node::<Sub2>((), (temp0, temp1));",
            "let a = wiring.node::<Sub0>((), (y, x));",
            "let b = wiring.node::<Sub1>(5, (x,));",
            "wiring.node::<Mul2>(2, (x,));",
        ]
    );
}

/// A crate depends on the arithmetic where it names it, and has the function that
/// makes a failure where a node can fail. A place in another part of the module names
/// its file (UNIT-1).
#[test]
fn a_crate_with_nodes_names_what_it_uses() {
    let crate_of = |body: &str| {
        let part = format!("module m part more\n{body}\n");
        let files = [
            ("m.hgl", "module m\nfn quiet(const n: i64) { }\n"),
            ("more.hgl", &part),
        ];
        let (output, said) = written(&files);
        assert_eq!(said, [""; 0]);
        let text = output.files[0].text.clone();
        let place = "at: ::hgl_engine::Place { file: \"more.hgl\", line: 2 },";
        assert!(text.contains(place), "{text}");
        (output.crates[0].uses.clone(), text.contains(FAILED))
    };
    let engine = vec!["hgl_engine".to_string()];
    let both = vec!["hgl_engine".to_string(), "hgl_value_rules".to_string()];
    for (body, uses, fails) in [
        ("fn f(x: f64) -> f64 => x * 0.5", &engine, false),
        ("fn f(x: i64) -> f64 => x / 2", &both, false),
        ("fn f(x: i64) -> i64 => -x", &both, true),
    ] {
        assert_eq!(crate_of(body), (uses.clone(), fails), "{body}");
    }
}

/// NUM-3, NUM-12: the policy is an argument of the candidate, and only that of the
/// entry is written, however it is given. Every other candidate is declined by name:
/// one written in HGL, one with an option in braces, and one of other types.
#[test]
fn every_other_candidate_is_declined_by_name() {
    let declined = [
        ("x //{zero: .error} y", "floordiv_` with `zero: .error`"),
        ("x %{zero: .error} y", "mod_` with `zero: .error`"),
        ("x /{zero: .error} y", "div_` with `zero: .error`"),
        ("x /{zero: .fail} y", "div_` with `zero: .fail`"),
        ("x /{zero: .nan} y", "div_` with `zero: .nan`"),
        ("a /{zero: Zero} b", "div_` with `zero: .nan`"),
        ("a //{zero: .nan} b", "floordiv_` with `zero: .nan`"),
        ("a //{zero: .fail} y", "floordiv_` with `zero: .fail`"),
        ("x %{zero: .nan} b", "mod_` with `zero: .nan`"),
        ("a %{zero: .fail} b", "mod_` with `zero: .fail`"),
        ("a + y", "add_`"),
        ("a * 2", "mul_`"),
        ("x > y", "gt_`"),
        ("x == y", "eq_`"),
        ("a =={abs: 0.5} b", "eq_`"),
        ("x > y && a > b", "gt_`"),
    ];
    let mut source = String::from("module m\nconst Zero: ZeroPolicy = .nan\n");
    let mut add = |index: usize, call: &str| {
        source.push_str(&format!(
            "fn f{index}(x: i64, y: i64, a: f64, b: f64) -> i64 {{ let c = {call} return x }}\n"
        ));
    };
    for (index, (call, _)) in declined.iter().enumerate() {
        add(index, &format!("{call}\n   "));
    }
    // The default policy may be written.
    add(
        declined.len(),
        "(x //{zero: .fail} y) + (a /{zero: .ieee} b)\n   ",
    );
    let (text, said) = module(&source);
    // The first is that of the constant. Each function takes two lines.
    let expected = declined.iter().enumerate();
    let expected =
        expected.map(|(index, (_, what))| format!("{}: the lifted call of `{what}", 3 + 2 * index));
    assert_eq!(said[1..], expected.collect::<Vec<_>>());
    assert_eq!(text.matches("\nfn f").count(), 2, "{text}");
    assert!(
        text.contains(&format!("\nfn f{}(", declined.len())),
        "{text}"
    );
}
