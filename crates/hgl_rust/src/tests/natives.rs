//! The Rust target's native table against pinned core, and the node of a lifted
//! call as text. `crates/hgl_rust_driver` compiles and runs such nodes with Cargo.

use std::collections::BTreeSet;

use hgl_analyser::{DeclarationKind, Detail};
use hgl_diagnostics::Diagnostics;
use hgl_lexer::{TokenKind, lex};
use hgl_source::SourceMap;

use super::{Native, Policy, later, numbers, temporal, tenors, text};
use crate::program::FAILED;
use crate::tests::{analysed, crate_text, golden, module, written};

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
    const TABLE: &[super::Elsewhere] = &[];
    for (name, written, elsewhere, deferred) in [
        ("numbers", numbers::WRITTEN, TABLE, numbers::DEFERRED),
        ("text", text::WRITTEN, TABLE, text::DEFERRED),
        ("temporal", temporal::WRITTEN, TABLE, temporal::DEFERRED),
        (
            "tenors",
            tenors::WRITTEN,
            tenors::ELSEWHERE,
            tenors::DEFERRED,
        ),
        ("later", later::WRITTEN, later::ELSEWHERE, later::DEFERRED),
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
            implemented.len() + elsewhere.len(),
            deferred.len()
        );
        for key in implemented {
            assert!(
                accounted.insert(key.clone()),
                "duplicate row: {}",
                key.join(" ")
            );
        }
        for (declaration, reason) in elsewhere.iter().chain(deferred) {
            assert!(!reason.trim().is_empty(), "missing reason: {declaration}");
            let key = declaration_tokens(declaration);
            assert!(accounted.insert(key), "duplicate row: {declaration}");
        }
    }
    // NATIVE-1: the inventory covers the pin plus each pending binding once.
    let mut expected = declared;
    for (declaration, reason) in later::AHEAD {
        assert!(!reason.trim().is_empty(), "missing reason: {declaration}");
        let key = declaration_tokens(declaration);
        assert!(
            expected.insert(key.clone()),
            "already declared or listed ahead twice: {declaration}"
        );
        assert!(accounted.insert(key), "duplicate row: {declaration}");
    }
    // A body ahead of the pin moves to its family's table once core declares it.
    for native in temporal::AHEAD {
        assert!(
            !declarations.iter().any(|(name, parameters, result, _)| {
                native.name == *name
                    && native.parameters == *parameters
                    && Some(native.result) == result.as_deref()
            }),
            "core declares it now: {native:?}"
        );
    }
    let missing: Vec<_> = expected
        .difference(&accounted)
        .map(|key| key.join(" "))
        .collect();
    let stale: Vec<_> = accounted
        .difference(&expected)
        .map(|key| key.join(" "))
        .collect();
    assert!(
        missing.is_empty() && stale.is_empty(),
        "missing rows: {missing:#?}\nstale rows: {stale:#?}"
    );
}

/// NATIVE-7: every Rust body belongs to exactly one operation. One ahead of the pinned
/// core belongs to a row that is marked so.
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
    for operation in hgl_lower::operations::OperationId::all().filter(|id| id.get().ahead) {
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

/// TYPE-2, NATIVE-7 (#5738): a core that declares `time_after_midnight` gets its body, in
/// value code and for a connection, whatever it calls the parameter.
#[test]
fn a_time_is_made_from_the_duration_since_midnight() {
    for parameter in ["since", "elapsed"] {
        let times = format!(
            "module core part times
native const fn time_after_midnight({parameter}: duration) -> time

export const fn day_time(span: duration) -> time => time_after_midnight(span)
export fn day_times(span: duration) -> time => time_after_midnight(span)
"
        );
        let used = "module m
test times {
    assert day_time(9h) == @09:00
    assert eval day_times([9h]) == [@09:00]
}
";
        let (output, said) = written(&[("times.hgl", &times), ("m.hgl", used)]);
        assert_eq!(said, [""; 0]);
        let text: String = output.files.iter().map(|file| &*file.text).collect();
        let body = "hgl_value_rules::temporal::Duration::after_midnight(since)";
        assert_eq!(text.matches(body).count(), 2, "{text}");
        for bound in [
            "(|since: ::hgl_value_rules::temporal::Duration|",
            "if let Some(&since) = since.value()",
        ] {
            assert!(text.contains(bound), "no `{bound}` in\n{text}");
        }
    }
}

/// TEN-10, TEN-11, TEN-12: core's month ends and weekdays are written in value code and, for
/// a date, as lifted calls. `DayOfWeek` is numbered from 1.
#[test]
fn month_ends_and_weekdays_are_written() {
    let (output, said) = written(&[(
        "m.hgl",
        "module m
const fn date_end(day: date) -> date => end_of_month(day)
const fn utc_end(day: datetime) -> datetime => end_of_month(day)
const fn civil_end(day: civil_datetime) -> civil_datetime => end_of_month(day)
const fn date_day(day: date) -> DayOfWeek => day_of_week(day)
const fn utc_day(day: datetime) -> DayOfWeek => day_of_week(day)
const fn civil_day(day: civil_datetime) -> DayOfWeek => day_of_week(day)
const fn first() -> DayOfWeek => DayOfWeek.monday
const fn numbered(n: i64) -> DayOfWeek => DayOfWeek(n)
const fn number(day: DayOfWeek) -> i64 => convert<i64>(day)
fn ends(day: date) -> date => end_of_month(day)
fn days(day: date) -> DayOfWeek => day_of_week(day)
",
    )]);
    assert_eq!(said, [""; 0]);
    let text = crate_text(&output, "m");
    for part in [
        "Member::new(0, \"DayOfWeek.monday\")",
        "1_i64 => Some(",
        "7_i64 => Some(",
        "name: \"end_of_month\"",
        "name: \"day_of_week\"",
    ] {
        assert!(text.contains(part), "no `{part}` in\n{text}");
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
fn a_lifted_pack_admits_each_entry_before_reduction() {
    let (text, said) = module(
        "module m
fn chain(a: bool, b: bool, c: bool) -> bool => all_(a, b, c)
",
    );
    assert!(said.is_empty(), "{said:?}");
    assert!(
        text.contains("hgl_value_rules::compare::all(values)"),
        "{text}"
    );
    assert!(text.contains("let values = &[p0, p1, p2]"), "{text}");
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
        let piece =
            crate::graphs::Writer::new(lowered, &names, module).graph((module, 0), None, &graph);
        let message = piece.reach.broken.unwrap().message;
        assert!(
            message.contains("the input `rhs` of the lifted call of `sub_`"),
            "{message}"
        );
    });
}

/// EXPR-2, NUM-11. Keep both options with their declared parameter.
#[test]
fn a_lifted_call_checks_both_tolerances() {
    let (text, said) = module(
        "module m
fn f(x: f64, y: f64) -> bool => eq_{rel: 0.1, abs: 0.5}(rhs: y, lhs: x)
",
    );
    assert!(said.is_empty(), "{said:?}");
    assert!(text.contains("hgl_value_rules::compare::eq_f64("), "{text}");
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
/// Plain numeric results support each explicit zero policy.
#[test]
fn unsupported_calls_name_the_missing_type_or_candidate() {
    let declined = [
        ("x //{zero: .error} y", "the type `result<i64, error>`"),
        ("x %{zero: .error} y", "the type `result<i64, error>`"),
        ("x /{zero: .error} y", "the type `result<f64, error>`"),
    ];
    let supported = [
        "x /{zero: .fail} y",
        "x /{zero: .nan} y",
        "a /{zero: Zero} b",
        "a //{zero: .nan} b",
        "a //{zero: .fail} y",
        "x %{zero: .nan} b",
        "a %{zero: .fail} b",
        "(x //{zero: .fail} y) + (a /{zero: .ieee} b)",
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
    for (index, call) in supported.iter().enumerate() {
        add(declined.len() + index, &format!("{call}\n   "));
    }
    let (text, said) = module(&source);
    // The constant is written (UNIT-13). Each function takes two lines.
    let expected = declined.iter().enumerate();
    let expected = expected.map(|(index, (_, what))| format!("{}: {what}", 3 + 2 * index));
    assert_eq!(said, expected.collect::<Vec<_>>());
    assert_eq!(
        text.matches("\nfn f").count(),
        supported.len() + 1,
        "{text}"
    );
    assert!(
        text.contains(&format!("\nfn f{}(", declined.len())),
        "{text}"
    );
}

/// Asserts that all of `source` is written, and that the text has each of `parts`.
fn writes(source: &str, parts: &[&str]) {
    let (text, said) = module(source);
    assert_eq!(said, [""; 0]);
    for part in parts {
        assert!(text.contains(part), "no `{part}` in\n{text}");
    }
}

/// TYPE-17, TEN-2 to TEN-4, TEN-9: a tenor is a value of value code, and no connection
/// carries one.
#[test]
fn a_tenor_is_written_in_value_code() {
    writes(
        "module m
const fn later(day: date, by: tenor) -> date => day + by
const fn twice(by: tenor) -> tenor => 2 * by + 1Y6M
const fn open(by: tenor) -> bool => by < 3B
const fn told(by: tenor?) -> str => format(\"{}\", by)
",
        &[
            "pub fn twice(mut by: ::hgl_value_rules::tenors::Tenor)",
            "::hgl_value_rules::tenors::Tenor::Moves { months: 18, days: 0 }",
            "::hgl_value_rules::tenors::Tenor::BusinessDays(3)",
            "hgl_value_rules::tenors::Tenor::plus(lhs, rhs)",
            "temp2.push_str(&::std::string::ToString::to_string(",
        ],
    );
    let (_, said) = module("module m\nfn kept(by: tenor) -> tenor => by\n");
    assert_eq!(said, ["2: the type `tenor`"]);
    // Nor is one a setting of a lifted call.
    let (_, said) =
        module("module m\nfn show(span: duration) -> str => format(\"{} {}\", span, 3M)\n");
    assert_eq!(said, ["2: the type `tenor`"]);
}

/// TYPE-7, OPS-6, OPS-7: a number that is written in the declaration is no place, and each
/// policy has its own form.
#[test]
fn an_enum_converts_from_its_numbers() {
    writes(
        "module m
enum Side { buy = -4, sell }
enum Nothing { }
const fn read(n: i64) -> result<Side, error> => convert<Side>(n)
const fn forced(n: i64) -> Side => convert<Side>(n, invalid: .fail)
const fn order(n: i64) -> CmpResult => convert<CmpResult>(n, invalid: .fail)
const fn number(of: CmpResult) -> i64 => convert<i64>(of)
const fn nothing(n: i64) -> Nothing? => convert<Nothing>(n)
",
        &[
            "::hgl_engine::Outcome<::hgl_engine::types::Member>",
            "::hgl_engine::Outcome::numbered(match temp3 { \
             -4_i64 => Some(::hgl_engine::types::Member::new(0, \"Side.buy\")), \
             -3_i64 => Some(::hgl_engine::types::Member::new(1, \"Side.sell\")), \
             _ => None::<::hgl_engine::types::Member> })",
            ").taken(crate::at(5))?",
            "3_i64 => Some(::hgl_value_rules::compare::CmpResult::Unordered), ",
            ").number()",
            "match temp3 { _ => None::<::hgl_engine::types::Member> }",
        ],
    );
}

/// OPS-6, OPS-7, FN-6: the four conversions of an enum over a connection, each a node.
#[test]
fn a_lifted_conversion_of_an_enum_is_a_node() {
    writes(
        "module m
enum Side { buy = 4, sell = 7 }
fn told(side: Side) -> str => convert<str>(side)
fn number(side: Side) -> i64 => convert<i64>(side)
fn read(n: i64) -> result<Side, error> => convert<Side>(n)
fn forced(n: i64) -> Side => convert<Side>(n, invalid: .fail)
",
        &[
            "([\"buy\", \"sell\"] as [&str; 2])[(p0).index() as usize]",
            "([4, 7] as [i64; 2])[(p0).index() as usize]",
            "type Out = ::hgl_engine::Outcome<::hgl_engine::types::Member>;",
            ").taken(Self::DESC.at)?",
        ],
    );
}

/// OPS-7, OPS-8: a native takes a member of core's enums as the Rust enum of the value rules,
/// and the null of an option. The reason of a failed conversion of octets is kept.
#[test]
fn a_native_takes_core_enums_and_nulls() {
    writes(
        "module m
const fn whole(x: f64, rounding: Rounding) -> i64 =>
    convert<i64>(x, rounding: rounding, invalid: .fail)
const fn octets(data: bytes, order: ByteOrder) -> result<i64, error> =>
    convert<i64>{order: order}(data)
",
        &[
            "rounding: ::hgl_value_rules::convert::Rounding",
            "::hgl_value_rules::convert::Rounding::HalfEven, ",
            "nan: ::std::option::Option<i64>",
        ],
    );
}

/// IDX-4: a read gives the value, a held null too, or the failure of a strict read as data.
#[test]
fn a_dictionary_read_gives_a_result() {
    writes(
        "module m
const fn read(book: dict<str, i64>, id: str) -> result<i64, error> => get(book, id)
const fn held(book: dict<str, i64?>, id: str) -> bool => is_ok(get(book, id))
const fn rows(book: dict<str, list<i64>>, id: str) -> list<i64> => get(book, id)
const fn among(ids: set<str>, id: str) -> bool => id in ids
const fn named(book: dict<str, i64>, id: str) -> bool => is_ok(get(key: id, store: book))
const fn earlier(a: set<i64>, b: set<i64>) -> bool => a < b
",
        &[
            "::hgl_engine::Outcome<i64>",
            "::hgl_engine::collections::get_result(temp3, &temp4)",
            // EXPR-2. Each in the order written.
            "{ let temp4: ::hgl_engine::types::Str = id.clone(); let temp3 = &book; ",
            ".taken(crate::at(4))?",
        ],
    );
}

/// COLL-6: `id in ids` of a set is a call of core's function, which looks for each member,
/// is true at the first that is found, and is false only after the last.
#[test]
fn a_set_is_asked_for_a_member() {
    let source = "module m\nconst fn among(ids: set<str>, id: str) -> bool => id in ids\n";
    let (output, said) = written(&[("m.hgl", source)]);
    assert_eq!(said, [""; 0]);
    let caller = &output.files[0].text;
    assert!(caller.contains("::core_::in_"), "{caller}");
    let mut files = output.files.iter();
    let core = files.find(|file| file.path == "crates/core_/src/lib.rs");
    let core = &core.unwrap().text;
    let (_, function) = core.split_once("fn in_").unwrap();
    let (before, after) = function.split_once("for member in (").unwrap();
    // The loop ends at the first brace that stands as far in as its line.
    let tab = before.rsplit('\n').next().unwrap();
    assert!(tab.trim().is_empty(), "{core}");
    let (pass, rest) = after.split_once(&format!("\n{tab}}}\n")).unwrap();
    let mut left = pass;
    for part in [
        "let temp4: ::hgl_engine::types::Str = member.clone(); ",
        "::hgl_engine::collections::get_result(temp3, &temp4)",
        ").is_ok() {",
        "return Ok(true);",
    ] {
        // Each comes after the one before it.
        let (_, after) = left
            .split_once(part)
            .unwrap_or_else(|| panic!("no `{part}` there in\n{core}"));
        left = after;
    }
    assert!(!pass.contains("return Ok(false);"), "{core}");
    assert!(rest.trim_start().starts_with("return Ok(false);"), "{core}");
}

/// IDX-10: a slice of a text and of octets, in value code and over a connection, whose ends
/// and `closed` are settings then.
#[test]
fn a_slice_takes_its_ends() {
    let source = "module m
const fn middle(text: str, n: i64) -> str => text[1:n]
const fn both(data: bytes) -> bytes => slice{closed: .both}(data, 1, 3)
fn head(text: str) -> str => slice(text, 0, 1)
";
    writes(
        source,
        &[
            ": ::hgl_engine::types::Member, ",
            "::hgl_engine::types::Member::new(0, \"ClosedEnds.begin\")",
        ],
    );
    let (output, _) = written(&[("m.hgl", source)]);
    let texts: Vec<_> = output.files.iter().map(|file| &*file.text).collect();
    let core = texts.concat();
    for part in [
        "hgl_value_rules::slices::slice_str(&text, step, closed, begin, end)",
        "hgl_value_rules::slices::slice_bytes(&data, step, closed, begin, end)",
        "closed: ::hgl_value_rules::slices::ClosedEnds",
    ] {
        assert!(core.contains(part), "no `{part}` in\n{core}");
    }
}
