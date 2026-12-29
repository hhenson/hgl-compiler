//! The Rust target's native table against pinned core, and the node of a lifted
//! call as text. `crates/hgl_rust_driver` compiles and runs such nodes with Cargo.

use std::collections::BTreeSet;

use hgl_analyser::{DeclarationKind, Detail};
use hgl_diagnostics::Diagnostics;
use hgl_lexer::{TokenKind, lex};
use hgl_source::SourceMap;

use super::{Native, Policy, later, numbers, temporal, tenors, text};
use crate::program::FAILED;
use crate::tests::{analysed, golden, module, written};

/// Normalize whitespace and comments without changing literals or token
/// boundaries. Keep constraints because two declarations can share a signature.
fn declaration_tokens(source: &str) -> Vec<String> {
    let mut sources = SourceMap::new();
    let file = sources.add("declaration.hgl", source).unwrap();
    lex(&sources, file, &mut Diagnostics::new())
        .into_iter()
        .filter(|token| !token.kind.is_trivia() && token.kind != TokenKind::Newline)
        .map(|token| source[token.span.range()].to_owned())
        .collect()
}

/// Check that a written body names a policy parameter of the declaration
/// and a member used in its signature or constraint.
fn has_policy(native: &Native, tokens: &[String]) -> bool {
    let (name, ty, member) = match native.policy {
        Policy::None => {
            return !tokens
                .windows(2)
                .any(|pair| pair == ["const", "zero"] || pair == ["const", "invalid"]);
        }
        Policy::Zero(member) => ("zero", "ZeroPolicy", member),
        Policy::Invalid(member) => ("invalid", "InvalidPolicy", member),
    };
    tokens
        .windows(4)
        .any(|part| part == ["const", name, ":", ty])
        && member.is_some_and(|member| tokens.windows(2).any(|part| part == [".", member]))
}

/// NATIVE-1, NATIVE-3: every native function in the pinned native parts occurs
/// once in the inventory. One declaration may have bodies for several
/// policy members (NUM-3, NUM-12, OPS-7, OPS-8).
#[test]
fn every_entry_is_a_native_candidate_of_core() {
    // The analyser's bundled-core check keeps CORE_FILES in sync with the pin.
    let (program, _) = analysed(&[]).unwrap_or_else(|said| panic!("{said}"));
    let core = &program.modules[program.core().unwrap()];
    let mut declarations = Vec::new();
    let mut declared = BTreeSet::new();
    for (item, detail) in core.declarations.iter().zip(&core.details) {
        if !matches!(
            item.kind,
            DeclarationKind::NativeCandidate(..)
                | DeclarationKind::NativeFunction(_)
                | DeclarationKind::NativeCandidateImplementation(_)
                | DeclarationKind::NativeImplementation(_)
        ) {
            continue;
        }
        let source = program.source(item.at.file).unwrap();
        if !source.name().starts_with("<core>/native/") {
            continue;
        }
        let Detail::Callable(signature) = detail else {
            panic!("no signature for {}", item.name);
        };
        let tokens = declaration_tokens(source.slice(item.span()));
        let candidate = matches!(item.kind, DeclarationKind::NativeCandidate(..));
        let parameters: Vec<_> = hgl_lower::operations::provider_order(signature, candidate)
            .map(|(_, parameter)| parameter.ty.to_string())
            .collect();
        let result = signature.result.as_ref().map(ToString::to_string);
        assert!(
            declared.insert(tokens.clone()),
            "duplicate declaration: {}",
            tokens.join(" ")
        );
        declarations.push((&item.name, parameters, result, tokens));
    }

    let mut accounted = BTreeSet::new();
    for (name, written, deferred) in [
        ("numbers", numbers::WRITTEN, numbers::DEFERRED),
        ("text", text::WRITTEN, text::DEFERRED),
        ("temporal", temporal::WRITTEN, temporal::DEFERRED),
        ("tenors", tenors::WRITTEN, tenors::DEFERRED),
        ("later", later::WRITTEN, later::DEFERRED),
    ] {
        let mut implemented = BTreeSet::new();
        for (index, native) in written.iter().enumerate() {
            let matches: Vec<_> = declarations
                .iter()
                .filter(|(name, parameters, result, tokens)| {
                    native.name == *name
                        && native.parameters == *parameters
                        && Some(native.result) == result.as_deref()
                        && has_policy(native, tokens)
                })
                .collect();
            let [(_, _, _, key)] = matches.as_slice() else {
                panic!(
                    "expected one declaration for {native:?}, found {}",
                    matches.len()
                );
            };
            assert!(
                !written[..index].iter().any(|other| {
                    other.name == native.name
                        && other.parameters == native.parameters
                        && other.result == native.result
                        && other.policy == native.policy
                }),
                "duplicate Rust body: {native:?}",
            );
            implemented.insert(key.clone());
        }
        println!(
            "{name}: {} written, {} deferred",
            implemented.len(),
            deferred.len()
        );
        for key in implemented {
            assert!(
                accounted.insert(key.clone()),
                "duplicate row: {}",
                key.join(" ")
            );
        }
        for (declaration, reason) in deferred {
            assert!(!reason.trim().is_empty(), "missing reason: {declaration}");
            let key = declaration_tokens(declaration);
            assert!(accounted.insert(key), "duplicate row: {declaration}");
        }
    }
    let missing: Vec<_> = declared
        .difference(&accounted)
        .map(|key| key.join(" "))
        .collect();
    let stale: Vec<_> = accounted
        .difference(&declared)
        .map(|key| key.join(" "))
        .collect();
    assert!(
        missing.is_empty() && stale.is_empty(),
        "missing rows: {missing:#?}\nstale rows: {stale:#?}"
    );
}

/// NATIVE-7: every Rust body belongs to exactly one operation.
#[test]
fn every_rust_body_has_one_operation() {
    let (program, _) = analysed(&[]).unwrap_or_else(|said| panic!("{said}"));
    let core = program.core().unwrap();
    let operations = hgl_lower::operations::Operations::of(&program);
    let mut bodies = BTreeSet::new();
    for index in 0..program.modules[core].declarations.len() {
        let Some(operation) = operations.get(core, index) else {
            continue;
        };
        for (index, body) in super::candidates(operation) {
            assert!(
                bodies.insert(index),
                "body matches multiple operations: {body:?}"
            );
        }
    }
    assert_eq!(
        bodies.len(),
        super::WRITTEN.iter().map(|rows| rows.len()).sum()
    );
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

    let temp0 = wiring.lifted::<Mul0>((7, \"\"), (), (x, y));
    wiring.lifted::<Add1>((0, \"rhs\"), 1, (temp0,))
}
";
    assert!(text.ends_with(expected), "{text}");
    assert!(text.contains(FAILED));
    // Both golden crates turn the same value-rule fault into an engine fault.
    for path in [
        "crates/bench_common/src/lib.rs",
        "crates/bench_scalar/src/lib.rs",
    ] {
        assert!(golden(path).contains(FAILED), "{path}");
    }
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
    let wired = text
        .lines()
        .filter(|line| line.contains("wiring.lifted::<"));
    assert_eq!(
        wired.map(str::trim).collect::<Vec<_>>(),
        [
            "let temp0 = wiring.lifted::<Add0>((0, \"\"), (), (x, y));",
            "let temp1 = wiring.lifted::<Add1>((0, \"\"), (), (x, y));",
            "wiring.lifted::<Add2>((0, \"\"), (), (temp0, temp1))",
            "let temp0 = wiring.lifted::<Add0>((0, \"rhs\"), k, (last,));",
            "let temp1 = wiring.lifted::<Sub1>((3, \"lhs\"), k, (last,));",
            "last = wiring.lifted::<Sub2>((3, \"\"), (), (temp0, temp1));",
            "let a = wiring.lifted::<Sub0>((6, \"\"), (), (y, x));",
            "let b = wiring.lifted::<Sub1>((3, \"lhs\"), 5, (x,));",
            "wiring.lifted::<Mul2>((7, \"rhs\"), 2, (x,));",
        ]
    );
}

/// FN-6, FN-19: the three inputs expand a single pack parameter.
#[test]
fn a_lifted_pack_is_declined_before_wiring_its_entries() {
    let (_, said) = module(
        "module m
fn chain(a: bool, b: bool, c: bool) -> bool => all_(a, b, c)
",
    );
    assert_eq!(said, ["2: the lifted call of `all_`"]);
}

/// EXPR-2, ERR-9: both connections can hold back the call (FN-11).
/// Exercise the writer with that admission policy on a lowered named call.
#[test]
fn a_lifted_call_reports_the_first_written_input() {
    use hgl_lower::{selection::Step, services::BodyId, wire::Wired};

    let source = "module m
fn f(x: i64, y: i64) -> i64 => sub_(rhs: y, lhs: x)
";
    crate::tests::lowered(&[("m.hgl", source)], |lowered| {
        let module = lowered.program.module_index("m").unwrap();
        let id = BodyId::Declared((module, 0));
        let mut graph = lowered.graphs.body(id).unwrap().as_ref().unwrap().clone();
        let Step::Wire(wire) = &mut graph.graph.body[0].steps[0] else {
            panic!("expected a wire");
        };
        let Wired::Lifted { lifted, .. } = &mut wire.what else {
            panic!("expected a lifted call");
        };
        for admission in &mut lifted.admits {
            admission.as_mut().unwrap().holds_back = true;
        }
        let names = crate::names::ProgramNames::of(lowered);
        let piece = crate::graphs::Writer::new(lowered, &names, module).graph(0, None, &graph);
        let message = piece.reach.broken.unwrap().message;
        assert!(
            message.contains("the input `rhs` of the lifted call of `sub_`"),
            "{message}"
        );
    });
}

/// EXPR-2, ERR-9: both options are unsupported. The first written wins.
#[test]
fn a_lifted_call_reports_the_first_written_refusal() {
    let (_, said) = module(
        "module m
fn f(x: f64, y: f64) -> bool => eq_{rel: 0.1, abs: 0.5}(rhs: y, lhs: x)
",
    );
    assert_eq!(
        said,
        ["2: the lifted call of `eq_` with a nondefault `rel`"]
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

/// NUM-3, NUM-9, NUM-12: a checked body is found but its result type is declined.
/// Unwritten candidates are declined by name, including with an explicit policy.
#[test]
fn unsupported_calls_name_the_missing_type_or_candidate() {
    let declined = [
        ("x //{zero: .error} y", "the type `result<i64, error>`"),
        ("x %{zero: .error} y", "the type `result<i64, error>`"),
        ("x /{zero: .error} y", "the type `result<f64, error>`"),
        (
            "x /{zero: .fail} y",
            "the lifted call of `div_` with `zero: .fail`",
        ),
        (
            "x /{zero: .nan} y",
            "the lifted call of `div_` with `zero: .nan`",
        ),
        (
            "a /{zero: Zero} b",
            "the lifted call of `div_` with `zero: .nan`",
        ),
        (
            "a //{zero: .nan} b",
            "the lifted call of `floordiv_` with `zero: .nan`",
        ),
        (
            "a //{zero: .fail} y",
            "the lifted call of `floordiv_` with `zero: .fail`",
        ),
        (
            "x %{zero: .nan} b",
            "the lifted call of `mod_` with `zero: .nan`",
        ),
        (
            "a %{zero: .fail} b",
            "the lifted call of `mod_` with `zero: .fail`",
        ),
        ("a + y", "the lifted call of `add_`"),
        ("a * 2", "the lifted call of `mul_`"),
        ("x > y", "the lifted call of `gt_`"),
        (
            "a =={abs: 0.5} b",
            "the lifted call of `eq_` with a nondefault `abs`",
        ),
        (
            "eq_{abs: 0.01}(a, b)",
            "the lifted call of `eq_` with a nondefault `abs`",
        ),
        ("x > y && a > b", "the lifted call of `gt_`"),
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
    let expected = expected.map(|(index, (_, what))| format!("{}: {what}", 3 + 2 * index));
    assert_eq!(said[1..], expected.collect::<Vec<_>>());
    assert_eq!(text.matches("\nfn f").count(), 2, "{text}");
    assert!(
        text.contains(&format!("\nfn f{}(", declined.len())),
        "{text}"
    );
}
