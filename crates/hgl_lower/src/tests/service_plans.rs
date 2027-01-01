//! Tests of the plan of each run's services and of its admission
//! ([`crate::services`], hgl-compiler#1997). The programs are the
//! specification's own examples, with the bodies it leaves out written
//! short.

use hgl_analyser::ServiceInstances;

use hgl_analyser::hir::{Expr, ExprKind, ServiceMember, walk_statements};
use hgl_analyser::{Detail, Program};
use hgl_diagnostics::Diagnostics;
use hgl_source::SourceMap;

use super::{PASSES, analysed, body, declaration};
use crate::Lowered;
use crate::instances::CallableLimits;
use crate::services::{BodyId, ChildKind, Composed, ServicePlan};

pub(super) const LIMITS: CallableLimits = CallableLimits {
    size: 1000,
    total: usize::MAX,
    depth: 64,
    growth: 4,
};

pub(super) const MARKET: (&str, &str) =
    ("market.hgl", include_str!("fixtures/services/market.hgl"));
pub(super) const LIVE: (&str, &str) = ("live.hgl", include_str!("fixtures/services/live.hgl"));
pub(super) const DESK: (&str, &str) = (
    "desk.hgl",
    include_str!("../../../hgl_cli/tests/hgraph/fixtures/services/examples.services.desk.hgl"),
);
const SAME_NAME: &str = include_str!("../../../hgl_cli/tests/hgraph/fixtures/full/services/m.hgl");
const WIRE: (&str, &str) = (
    "wire.hgl",
    include_str!("../../../hgl_cli/tests/hgraph/fixtures/services/examples.services.wire.hgl"),
);

/// The printed services of `lowered`, each place as its source text.
fn printed(sources: &SourceMap, lowered: &Lowered) -> String {
    let all = crate::print::lowered(lowered);
    let start = all.find("=== services").expect("a program with services");
    let files: std::collections::HashMap<_, _> = lowered
        .program
        .modules
        .iter()
        .flat_map(|module| &module.files)
        .map(|input| (input.file.to_string(), sources.file(input.file)))
        .collect();
    let mut out = String::new();
    for word in all[start..].split_inclusive([' ', '\n']) {
        let place = word.trim_end();
        let written = place.strip_prefix('@').and_then(|place| {
            let (file, span) = place.split_once(':')?;
            let (start, end) = span.split_once("..")?;
            let file = files.get(file)?;
            file.text()
                .get(start.parse::<usize>().ok()?..end.parse::<usize>().ok()?)
        });
        match written {
            Some(written) => {
                let line = written.split_whitespace().collect::<Vec<_>>().join(" ");
                let short: String = line.chars().take(60).collect();
                out.push_str(&format!("`{short}`{}", &word[place.len()..]));
            }
            None => out.push_str(word),
        }
    }
    out
}

/// Each report of the admission of `files`: its code, its rule, the source
/// text it is at, and its message.
pub(super) fn failures(files: &[(&str, &str)]) -> Vec<String> {
    reported(files, |program, diagnostics| {
        crate::admit(program, LIMITS, diagnostics);
    })
}

/// [`failures`], of the lowering of `files`.
pub(super) fn reports(files: &[(&str, &str)]) -> Vec<String> {
    reported(files, |program, diagnostics| {
        crate::lower(program, LIMITS, PASSES, diagnostics);
    })
}

fn reported(files: &[(&str, &str)], stage: impl FnOnce(&Program, &mut Diagnostics)) -> Vec<String> {
    let (sources, program) = analysed(files);
    let mut diagnostics = Diagnostics::new();
    stage(&program, &mut diagnostics);
    diagnostics
        .as_slice()
        .iter()
        .map(|report| {
            let at = report.primary;
            let written = sources.file(at.file).slice(at.span);
            let written = written.split_whitespace().collect::<Vec<_>>().join(" ");
            format!(
                "{} {} `{written}`: {}",
                report.code.as_str(),
                report.rule.unwrap_or("no rule"),
                report.message
            )
        })
        .collect()
}

/// Checks the printed services of `files` against the golden `name`.
/// `HGL_UPDATE_GOLDENS=1` writes it again.
fn golden(name: &str, files: &[(&str, &str)]) {
    let (sources, program) = analysed(files);
    let mut diagnostics = Diagnostics::new();
    let lowered = crate::lower(&program, LIMITS, PASSES, &mut diagnostics);
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    let printed = printed(&sources, &lowered);
    let printed = super::golden::name_core_declarations(&program, &printed);
    let file = hgl_test_paths::path!("CARGO_MANIFEST_DIR")
        .join("src/tests/goldens")
        .join(format!("services_{name}.lowered"));
    if std::env::var_os("HGL_UPDATE_GOLDENS").is_some() {
        std::fs::write(&file, &printed).expect("a golden written");
        return;
    }
    let kept = std::fs::read_to_string(&file).unwrap_or_default();
    assert_eq!(kept, printed, "HGL_UPDATE_GOLDENS=1 writes it again");
}

/// Lowers `files`, which pass admission, and gives `check` what it makes.
fn planned(files: &[(&str, &str)], check: impl FnOnce(&Lowered)) {
    let program = super::program(files);
    let mut diagnostics = Diagnostics::new();
    let lowered = crate::lower(&program, LIMITS, PASSES, &mut diagnostics);
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    check(&lowered);
}

/// The one plan of `lowered`.
fn only<'l>(lowered: &'l Lowered) -> &'l ServicePlan {
    let mut plans = lowered.services.plans();
    let (_, _, plan) = plans.next().expect("a plan");
    assert!(plans.next().is_none(), "one plan");
    plan
}

/// The body of `name` of module `path`, which is written once.
fn declared(program: &Program, path: &str, name: &str) -> BodyId {
    let module = program.module_index(path).expect("the module");
    BodyId::Declared((module, declaration(&program.modules[module], name)))
}

/// How each instance of `lowered` is written, by its number.
fn instances(lowered: &Lowered) -> Vec<String> {
    let services = lowered.services.instances().iter();
    services
        .map(|one| {
            let name = lowered
                .program
                .instance_text(one.interface, &one.generics, &one.type_packs);
            match &one.path {
                Some(path) => format!("{name} at {path}"),
                None => name,
            }
        })
        .collect()
}

/// SVC-3, SVC-11 items 1 and 10, SVC-12: the model has two graphs of `fix`
/// and starts two of `fix_socket`. A channel call with no path names the
/// instance at the path of its own graph.
#[test]
fn the_plan_of_the_model() {
    golden("market", &[MARKET, LIVE]);
}

/// SVC-4 to SVC-6, SVC-11 item 2: the binds of a test serve each of its
/// evals, and one graph serves every client of an instance.
#[test]
fn the_plan_of_desk() {
    golden("desk", &[DESK]);
}

/// SVC-13, SVC-28: a stub serves the channel that the adaptor under test
/// calls.
#[test]
fn the_plan_of_wire() {
    golden("wire", &[WIRE]);
}

/// `file` with `from` written as `to`.
pub(super) fn with(file: (&'static str, &str), from: &str, to: &str) -> (&'static str, String) {
    assert_eq!(file.1.matches(from).count(), 1, "`{from}` once");
    (file.0, file.1.replace(from, to))
}

/// The failures of the application of the model with `from` as `to`.
fn live(from: &str, to: &str) -> Vec<String> {
    let live = with(LIVE, from, to);
    failures(&[MARKET, (live.0, &live.1)])
}

/// SVC-11 item 7: "Admission fails where an instance that is called is not
/// bound", here in the graph of the entry and in a child of it.
#[test]
fn an_instance_called_and_not_bound_fails() {
    assert_eq!(
        live("bind market::fix at \"venue.b\"\n", ""),
        [
            "admission.not_bound SVC-11 `quotes{path: VENUE}(symbol)`: `quotes` at \"venue.b\" is \
          called, and no `bind` of the run serves it"
        ]
    );
}

/// CTRL-1, CTRL-15, SVC-11 item 7: bind only the instance an ordinary
/// choice composes, including where a switch selects its default.
#[test]
fn an_ordinary_choice_only_requires_the_selected_service() {
    for body in [
        "if LIVE { return quotes{path: \"a\"}() }\n        return quotes{path: \"b\"}()",
        "switch ROUTE { case 1: return quotes{path: \"a\"}() }\n        return quotes{path: \"b\"}()",
        "let chosen = if LIVE { let pick = true\n            pick } else { false }\n        return if chosen { quotes{path: \"a\"}() } else { quotes{path: \"b\"}() }",
        "let chosen = LIVE\n        return if chosen { quotes{path: \"a\"}() } else { quotes{path: \"b\"}() }",
        "let chosen = ROUTE\n        switch chosen { case 1: return quotes{path: \"a\"}()
                         default: return quotes{path: \"b\"}() }",
        "switch ROUTE { case 2: return quotes{path: \"b\"}()
                         default: return quotes{path: \"a\"}() }",
    ] {
        let text = format!(
            r#"module m
const LIVE: bool = true
const ROUTE: i64 = 1
feed quotes() -> i64
adaptor prices serves quotes {{ quotes = 7 }}
fn first() -> i64 {{ {body} }}
test t {{
    bind prices at "a"
    let seen = eval first()
}}
"#
        );
        let failed = failures(&[("m.hgl", &text)]);
        assert!(failed.is_empty(), "{failed:#?}");
        let wrong_bind = text.replace("bind prices at \"a\"", "bind prices at \"b\"");
        let failed = failures(&[("m.hgl", &wrong_bind)]);
        assert_eq!(failed.len(), 1, "{failed:#?}");
        assert!(
            failed[0].starts_with("admission.not_bound SVC-11 `quotes{path: \"a\"}()`"),
            "{failed:#?}"
        );
    }
}

/// SVC-11 item 7: a channel that the body of a bound adaptor calls is an
/// instance called.
#[test]
fn a_channel_called_and_not_bound_fails() {
    let wire = with(WIRE, "    bind echo\n", "");
    assert_eq!(
        failures(&[(wire.0, &wire.1)]),
        [
            "admission.not_bound SVC-11 `wire(7)`: the default instance of `wire` is called, and no \
          `bind` of the run serves it"
        ]
    );
}

/// SVC-11 item 7: a test with no `bind`. Each service is said once,
/// however many evals call it.
#[test]
fn a_test_with_no_bind_fails() {
    let desk = with(DESK, "    bind desk\n", "");
    let failed = failures(&[(desk.0, &desk.1)]);
    let codes: Vec<&str> = failed
        .iter()
        .filter_map(|line| line.split(':').next())
        .collect();
    assert_eq!(
        codes,
        [
            "admission.not_bound SVC-11 `limit()`",
            "admission.not_bound SVC-11 `scaled(key)`",
            "admission.not_bound SVC-11 `doubled(value)`",
            "admission.not_bound SVC-11 `doubled(value)`",
        ]
    );
}

/// A module whose `VENUE` is a constant (UNIT-13) that a generic helper
/// gives, which the constant reader does not follow.
const UNREAD: &str = r#"module m
const fn same<T>(value: T) -> T => value
const VENUE: str = same("venue.a")
subscribe quotes(symbol: str) -> f64
channel wire(send: i64) -> i64
fn all(keys: set<str>) -> dict<str, f64> { when { } }
fn once(f: fn(str) -> f64, s: str) -> f64 => f(s)
fn deep(s: str) -> f64 => quotes{path: VENUE}(s)
fn picked(on: bool, s: str) -> f64 => if on { deep(s) } else { 0.0 }
adaptor fix serves quotes { quotes = all(quotes.keys) }
adaptor sent serves quotes {
    let got = wire{path: VENUE}(7)
    quotes = all(quotes.keys)
}
adaptor echo serves wire { wire = wire.send }
"#;

/// The failures of `UNREAD` with `entry` run in a test of `binds`.
fn unread(binds: &str, entry: &str) -> Vec<String> {
    let text = format!(
        "{UNREAD}fn entry(s: str) -> f64 => {entry}\n\
         test t {{\n{binds}\n    let seen = eval entry([\"x\"])\n}}\n"
    );
    failures(&[("m.hgl", &text)])
}

/// The report of a `path` that is not worked out, written `VENUE`.
const PATH_UNREAD: &str = "admission.path_unread SVC-3 `VENUE`: this `path` is a constant that \
                           the compiler does not work out, so the instance it names is not known";

/// SVC-3 item 2, SVC-11 item 7, UNIT-13: a client whose path is not worked
/// out is no client of the default instance, and is not left out. The run
/// fails, with a `bind` or with none, wherever the call stands.
#[test]
fn a_client_whose_path_is_not_worked_out_fails() {
    for entry in [
        "quotes{path: VENUE}(s)",
        "deep(s)",
        "once(quotes{path: VENUE}, s)",
        "quotes(s) + deep(s)",
        "picked(true, s)",
    ] {
        assert_eq!(unread("    bind fix", entry), [PATH_UNREAD], "{entry}");
    }
    assert_eq!(unread("", "quotes{path: VENUE}(s)"), [PATH_UNREAD]);
    assert_eq!(unread("", "deep(s)"), [PATH_UNREAD]);
}

/// SVC-11 items 1, 7 and 8: a `bind` whose path is not worked out serves no
/// default instance. Which instance it does serve is not known, so no other
/// is said to be unbound.
#[test]
fn a_bind_whose_path_is_not_worked_out_fails() {
    let bind = "    bind fix at VENUE";
    for entry in ["quotes(s)", "quotes{path: \"venue.a\"}(s)"] {
        assert_eq!(unread(bind, entry), [PATH_UNREAD], "{entry}");
    }
    let both = format!("    bind fix\n{bind}");
    assert_eq!(unread(&both, "quotes(s)"), [PATH_UNREAD], "not bound twice");
    let two = unread(bind, "deep(s)");
    assert_eq!(two, [PATH_UNREAD, PATH_UNREAD], "the `bind` and the call");
}

/// SVC-12, SVC-13: a channel call of a bound adaptor is held to the same.
#[test]
fn a_channel_call_whose_path_is_not_worked_out_fails() {
    assert_eq!(unread("    bind sent", "quotes(s)"), [PATH_UNREAD]);
    let both = "    bind sent\n    bind echo";
    assert_eq!(unread(both, "quotes(s)"), [PATH_UNREAD]);
}

/// SVC-16 items 2 and 3, SVC-3 item 2: checking positivity does not
/// require a path. A skipped site supplies no member (SVC-13).
#[test]
fn a_skipped_call_with_an_unread_path_keeps_its_obligations() {
    let check = |most: i64, read: &str| {
        let text = format!(
            r#"{UNREAD}
fn entry(s: str) -> f64 => quotes(s)
adaptor idle{{most: i64}} serves quotes {{
    for i in 0..<0 {{ let skipped = burst{{max_burst: most}}(wire{{path: VENUE}}(1)) }}
    {read}
    quotes = all(quotes.keys)
}}
test t {{
    bind idle{{most: {most}}}
    let seen = eval entry(["x"])
}}
"#
        );
        failures(&[("m.hgl", &text)])
    };
    assert_eq!(
        check(0, ""),
        ["channel.receiving SVC-16 `most`: `max_burst` is more than zero, and this is 0"]
    );
    assert!(check(1, "").is_empty());
    assert!(check(1, "if most > 2 { let state_of_link = wire.status }").is_empty());
}

/// SVC-13, SVC-17: the skipped site has no instance and takes no caller slot.
#[test]
fn a_member_input_is_not_a_second_caller() {
    let text = r#"module m
channel wire(send: i64) -> i64
feed heard() -> i64
feed other() -> i64
adaptor idle{enabled: bool} serves heard {
    for i in 0..<0 { let skipped = wire{path: "a"}(i) }
    if enabled { for j in 0..<1 { let possible = wire{path: "b"}(j) } }
    let status = wire.status
    heard = 5
}
adaptor sender serves other { other = wire{path: "a"}(2) }
adaptor echo serves wire { wire = wire.send }
test t {
    bind idle{enabled: true}
    bind sender
    bind echo at "a"
    bind echo at "b"
    let seen = eval heard()
}
"#;
    planned(&[("m.hgl", text)], |lowered| {
        let plan = only(lowered);
        let names = instances(lowered);
        let sent: Vec<_> = plan
            .sends
            .iter()
            .map(|s| names[s.instance].as_str())
            .collect();
        assert_eq!(sent, ["wire at b", "wire at a"]);
    });
}

/// CTRL-15, SVC-11 item 7, SVC-13: a guaranteed pass supplies the
/// member even though construction still counts repeated calls.
#[test]
fn a_guaranteed_pass_needs_only_its_own_server() {
    let text = r#"module m
channel sink(send: i64)
feed link() -> channel_status
adaptor reader serves link {
    for i in 0..<0 { sink{path: "a"}(i) }
    for j in 0..<1 { sink{path: "b"}(j) }
    link = sink.status
}
adaptor drains serves sink { }
test t {
    bind reader
    bind drains at "b"
    let seen = eval link()
}
"#;
    for body in [
        text.to_owned(),
        text.replace("for j in 0..<1", "let end = 1\n    for j in 0..<end"),
    ] {
        planned(&[("m.hgl", &body)], |lowered| {
            let plan = only(lowered);
            assert_eq!(plan.sends.len(), 1);
            assert_eq!(instances(lowered)[plan.sends[0].instance], "sink at b");
            let sites = lowered
                .services
                .sites(declared(lowered.program, "m", "reader"))
                .unwrap();
            assert_eq!(sites.channels[0].composed, Composed::CountedAtConstruction);
        });
    }
}

/// A path that is not worked out fails only a run that reaches it.
#[test]
fn a_path_not_worked_out_and_not_reached_is_admitted() {
    assert!(unread("    bind fix", "quotes(s)").is_empty());
}

/// A module whose `N` and `M` are constants that lowering does not work out.
/// A graph or an adaptor called with `N` has an instance, which reads it, and
/// one called with `N + 1` has none (GEN-2, UNIT-13).
pub(super) const UNMADE: &str = r#"module m
const fn same<T>(value: T) -> T => value
const N: i64 = same(2)
const M: i64 = same(3)
subscribe quotes(symbol: str) -> f64
subscribe lots<const K: i64>(symbol: str) -> f64
subscribe second<const K: i64>(symbol: str) -> f64
channel wire(send: i64) -> i64
operator score<T>(value: T, s: str) -> f64
impl fn score(value: i64, s: str) -> f64 => quotes(s)
fn all(keys: set<str>) -> dict<str, f64> { when { } }
operator opened<A, R>(value: A) -> R
impl const fn opened(value: i64) -> i64 => value
fn summed<T, const K: i64>(value: T) -> f64 requires opened(T) {
    let sum = opened(value) + opened(value)
    1.0 * K
}
fn negated<T, const K: i64>(value: T) -> f64 requires opened(T) {
    let less = -opened(value)
    1.0 * K
}
fn send<T>(event: T) { audit(1.0) }
fn sum<T>(a: T, b: T) -> T {
    audit(1.0)
    return a
}
const LIVE: bool = false
fn optional<const K: i64>(s: str) -> f64 => if LIVE { quotes(s) } else { 1.0 * K }
fn early<const K: i64>(s: str) -> f64 {
    if !LIVE { return 1.0 * K }
    return quotes(s)
}
fn times<const K: i64>(s: str) -> f64 => quotes(s) * K
fn outer<const K: i64>(s: str) -> f64 => times<K>(s)
fn plain<const K: i64>(s: str) -> f64 => 1.0 * K
fn lot<const K: i64>(s: str) -> f64 => lots<K>(s)
impl fn score<T>(value: T, s: str) -> f64 => 1.0
struct Lot { size: f64 }
publish audit(event: f64)
impl fn add_(lhs: Lot, rhs: Lot) -> f64 => quotes("a")
impl fn neg_(value: Lot) -> f64 => quotes("a")
operator pick<A, R>(value: A) -> R
impl fn pick(value: i64) -> i64 => value
impl fn pick<T>(value: T) -> str => "a"
fn scored<const K: i64>(s: str) -> f64 => score(7, s) * K
fn chosen<T, const K: i64>(value: T, s: str) -> f64 => score(pick(value), s) * K
fn once(f: fn(str) -> f64, s: str) -> f64 => f(s)
fn often<const K: i64>(f: fn(str) -> f64, s: str) -> f64 => f(s) * K
fn beside(f: fn(str) -> f64, s: str) -> f64 => f(s) + quotes(s)
fn picked(on: bool, s: str) -> f64 => if on { times<N + 1>(s) } else { 0.0 }
adaptor fix serves quotes { quotes = all(quotes.keys) }
adaptor log serves audit { }
adaptor fix_lots<const K: i64> serves lots<K> { lots = all(lots.keys) }
adaptor pair<const K: i64> serves lots<K>, second<K> {
    lots = all(lots.keys)
    second = all(second.keys)
}
adaptor pair_client<const K: i64> serves lots<K>, second<K> {
    let got = quotes("a")
    lots = all(lots.keys)
    second = all(second.keys)
}
adaptor fix_second<const K: i64> serves second<K> { second = all(second.keys) }
adaptor client<const K: i64> serves lots<K> {
    let got = quotes("a")
    lots = all(lots.keys)
}
adaptor sent<const K: i64> serves lots<K> {
    let got = wire(7)
    lots = all(lots.keys)
}
"#;

/// The failures of `UNMADE` with `entry` run in a test of `binds`, under
/// `limits`: the code and the place of each.
fn unmade_under(limits: CallableLimits, binds: &str, entry: &str) -> Vec<String> {
    let text = format!(
        "{UNMADE}fn entry(s: str) -> f64 => {entry}\n\
         test t {{\n{binds}\n    let seen = eval entry([\"x\"])\n}}\n"
    );
    let failed = reported(&[("m.hgl", &text)], |program, diagnostics| {
        crate::admit(program, limits, diagnostics);
    });
    let place = |line: &String| match line.split_once("`: ") {
        Some((place, _)) => format!("{place}`"),
        None => line.clone(),
    };
    failed.iter().map(place).collect()
}

fn unmade(binds: &str, entry: &str) -> Vec<String> {
    unmade_under(LIMITS, binds, entry)
}

/// GEN-2, UNIT-13, SVC-11 item 7: a constant is a generic value argument
/// though the compiler does not work it out, so the graph has an instance and
/// the run is held to what that calls.
#[test]
fn a_graph_for_a_constant_not_worked_out_says_what_it_calls() {
    let not_bound = |at: &str| format!("admission.not_bound SVC-11 `{at}`");
    for (entry, at) in [
        ("times<N>(s)", "quotes(s)"),
        ("outer<N>(s)", "quotes(s)"),
        ("once(times<N>, s)", "quotes(s)"),
        ("lot<N>(s)", "lots<K>(s)"),
    ] {
        assert_eq!(unmade("", entry), [not_bound(at)], "{entry}");
    }
    assert!(unmade("    bind fix", "outer<N>(s)").is_empty());
    assert!(unmade("    bind fix_lots", "lot<N>(s)").is_empty());
    assert_eq!(
        unmade("    bind client<N>", "lot<N>(s)"),
        [not_bound("quotes(\"a\")")]
    );
    assert!(unmade("    bind fix\n    bind client<N>", "lot<N>(s)").is_empty());
}

/// SVC-3b items 2, 5 and 6, SVC-11 item 8, UNIT-13: an instance is told from
/// another by the value of its arguments. Where one is a constant that is not
/// worked out, the two may be one, and the run fails: it does not take the
/// generic binding where the one written for the value serves, nor two
/// bindings of one instance.
#[test]
fn an_instance_that_may_be_another_fails() {
    for (binds, entry, at) in [
        ("bind fix_lots<2>", "lots<N>(s)", "lots<N>(s)"),
        (
            "bind fix_lots\n    bind fix_lots<2>",
            "lots<N>(s)",
            "lots<N>(s)",
        ),
        (
            "bind fix_lots\n    bind fix_lots<2>",
            "lot<N>(s)",
            "lots<K>(s)",
        ),
        ("bind fix_lots", "lots<2>(s) + lots<N>(s)", "lots<N>(s)"),
        ("bind fix_lots", "lots<N>(s) + lots<2>(s)", "lots<2>(s)"),
        ("bind fix_lots<N>", "lots<M>(s)", "lots<M>(s)"),
        (
            "bind fix_lots<2>\n    bind fix_lots<N>",
            "plain<2>(s)",
            "bind fix_lots<N>",
        ),
        ("bind fix_lots<2>", "lots<N + 1>(s)", "lots<N + 1>(s)"),
    ] {
        let told = format!("admission.arguments_unread SVC-3b `{at}`");
        assert_eq!(unmade(binds, entry), [told], "{binds}, {entry}");
    }
    // The same constant is the same as itself, and another path is another
    // instance.
    for (binds, entry) in [
        ("bind fix_lots<N>", "lots<N>(s) + lot<N>(s)"),
        ("bind fix_lots\n    bind fix_lots<N>", "lot<N>(s)"),
        ("bind fix_lots\n    bind fix_lots<2> at \"a\"", "lot<N>(s)"),
        ("bind fix_lots\n    bind fix_lots<2>", "lots<3>(s)"),
    ] {
        assert!(unmade(binds, entry).is_empty(), "{binds}, {entry}");
    }
}

/// SVC-3b items 2 and 6, UNIT-13: a generic binding made for one interface
/// that its adaptor serves is held to what serves the others too, in whatever
/// order the run calls them.
#[test]
fn every_instance_a_generic_binding_makes_is_held_to_the_others() {
    for pair in ["pair", "pair_client"] {
        for (written, one, other) in [("2", "2", "N"), ("N", "N", "2"), ("N", "N", "M")] {
            let binds = format!("bind fix\n    bind {pair}\n    bind fix_second<{written}>");
            let told = format!("admission.arguments_unread SVC-3b `bind {pair}`");
            for entry in [
                format!("second<{one}>(s) + lots<{other}>(s)"),
                format!("lots<{other}>(s) + second<{one}>(s)"),
                format!("lots<{other}>(s)"),
            ] {
                assert_eq!(unmade(&binds, &entry), [&*told], "{binds}, {entry}");
            }
        }
    }
}

/// SVC-3b item 6: a binding written for the arguments specialises, and the
/// generic one leaves it the instance, also where the two are written with one
/// constant that is not worked out.
#[test]
fn a_generic_binding_leaves_the_instance_written_for_its_arguments() {
    for (size, entry) in [
        ("2", "lots<2>(s)"),
        ("2", "second<2>(s) + lots<2>(s)"),
        ("N", "lots<N>(s)"),
        ("N", "lots<N>(s) + second<N>(s)"),
    ] {
        let text = format!(
            "{UNMADE}fn entry(s: str) -> f64 => {entry}\n\
             test t {{\n    bind pair\n    bind fix_second<{size}>\n    \
             let seen = eval entry([\"x\"])\n}}\n"
        );
        planned(&[("m.hgl", &text)], |lowered| {
            let plan = only(lowered);
            let names = instances(lowered);
            let serves: Vec<(&str, bool, bool)> = plan
                .graphs
                .iter()
                .flat_map(|graph| {
                    let generic = plan.bindings[graph.binding].generic;
                    let served = graph.serves.iter();
                    served.map(move |one| (one.instance, generic, one.displaced))
                })
                .map(|(instance, generic, displaced)| (&*names[instance], generic, displaced))
                .collect();
            let (lots, second) = (format!("lots<{size}>"), format!("second<{size}>"));
            assert_eq!(
                serves,
                [
                    (&*second, false, false),
                    (&*lots, true, false),
                    (&*second, true, true),
                ],
                "{entry}"
            );
        });
    }
}

/// SVC-11 item 7, GEN-2, UNIT-13: a client in a graph that has no instance,
/// as a value argument is a sum that is not worked out, is not left out. The run fails,
/// with a `bind` or with none, wherever the call stands.
#[test]
fn a_client_in_a_graph_with_no_instance_fails() {
    for (entry, at) in [
        ("times<N + 1>(s)", "times<N + 1>(s)"),
        ("outer<N + 1>(s)", "outer<N + 1>(s)"),
        ("once(times<N + 1>, s)", "times<N + 1>"),
        ("picked(true, s)", "times<N + 1>(s)"),
        ("scored<N + 1>(s)", "scored<N + 1>(s)"),
        ("chosen<i64, N + 1>(1, s)", "chosen<i64, N + 1>(1, s)"),
    ] {
        let told = format!("admission.graph_unmade SVC-11 `{at}`");
        assert_eq!(unmade("", entry), [told], "{entry}");
    }
    let told = "admission.graph_unmade SVC-11 `times<N + 1>(s)`";
    assert_eq!(unmade("    bind fix", "times<N + 1>(s)"), [told]);
    assert_eq!(
        unmade("", "times<2>(s)"),
        ["admission.not_bound SVC-11 `quotes(s)`"],
        "one that is made says what it calls"
    );
}

/// A graph with no instance that calls no service leaves nothing unknown,
/// and a service that it is given is a client of the body that gives it.
#[test]
fn a_graph_with_no_instance_and_no_client_is_admitted() {
    assert!(unmade("", "plain<N + 1>(s)").is_empty());
    assert!(unmade("    bind fix", "often<N + 1>(quotes, s)").is_empty());
    assert_eq!(
        unmade("", "often<N + 1>(quotes, s)"),
        ["admission.not_bound SVC-11 `quotes`"]
    );
}

/// SVC-11 items 7 and 10, SVC-3b item 5: the clients and the channel calls of
/// a bound adaptor that has no instance, with its arguments written or taken
/// from the call that uses it. One that calls nothing is admitted.
#[test]
fn a_bound_adaptor_with_no_instance_fails() {
    for (bind, entry) in [
        ("bind client<N + 1>", "lots<N + 1>(s)"),
        ("bind client<N + 1>", "plain<2>(s)"),
        ("bind client", "lots<N + 1>(s)"),
        ("bind sent<N + 1>", "lots<N + 1>(s)"),
        ("bind sent", "lots<N + 1>(s)"),
    ] {
        let told = format!("admission.graph_unmade SVC-11 `{bind}`");
        assert_eq!(unmade(bind, entry), [told], "{bind}, {entry}");
    }
    assert!(unmade("bind fix_lots<N + 1>", "lots<N + 1>(s)").is_empty());
    assert!(unmade("bind fix_lots", "lots<N + 1>(s)").is_empty());
}

/// SVC-11 item 7 and CTRL-1: a graph whose instance is missing only
/// triggers the service admission check if it may compose a service call.
#[test]
fn an_unmade_graph_skips_its_dead_service_call() {
    assert!(unmade("", "optional<N + 1>(s)").is_empty());
    // CTRL-5, SVC-11: the selected return excludes the fallback service.
    assert!(unmade("", "early<N + 1>(s)").is_empty());
}

/// GEN-7: a symbol that a declared body leaves to its instances is taken to be
/// of each graph that implements its operator.
#[test]
fn a_symbol_in_a_graph_with_no_instance_may_call_a_service() {
    for entry in ["summed<i64, N + 1>(1)", "negated<i64, N + 1>(1)"] {
        let told = format!("admission.graph_unmade SVC-11 `{entry}`");
        assert_eq!(unmade("", entry), [told]);
    }
}

/// FN-17: a function given to a graph with no instance has none itself, so
/// its client is lost with the graph's body, and the graph is reported.
#[test]
fn a_function_given_to_a_graph_with_no_instance_fails() {
    for given in ["times<2>", "fn(k: str) => times<2>(k)"] {
        let entry = format!("often<N + 1>({given}, s)");
        let told = format!("admission.graph_unmade SVC-11 `{entry}`");
        assert_eq!(unmade("", &entry), [told]);
    }
    assert!(unmade("", "often<N + 1>(plain<2>, s)").is_empty());
}

/// CTRL-7: the pass asks for no instance of the child of a native `map` or
/// `reduce` that it does not read. That is not one it could not make.
#[test]
fn a_child_that_is_not_asked_for_is_admitted() {
    let run = |body: &str, input: &str, given: &str| {
        let text = format!(
            "{UNMADE}fn entry(xs: {input}) -> f64 {{\n    {body}\n}}\n\
             test t {{\n    bind log\n    let seen = eval entry([{given}])\n}}\n"
        );
        failures(&[("m.hgl", &text)])
    };
    let dict = ("dict<str, f64>", "{\"a\": 1.0}");
    let row = ("list<f64, 2>", "[1.0, 2.0]");
    for (body, (input, given)) in [
        ("map(send<f64>, xs)\n    1.0", row),
        (
            "reduce{associative: true, commutative: true}(sum<f64>, xs, 0.0)",
            dict,
        ),
        (
            "reduce{associative: true, commutative: true}(fn(a: f64, b: f64) => sum<f64>(a, b), xs, 0.0)",
            dict,
        ),
    ] {
        let failed = run(body, input, given);
        assert!(failed.is_empty(), "{body}, {input}: {failed:#?}");
    }
}

/// FN-17: an instance that the target's limits decline is held to the same.
#[test]
fn a_client_in_a_graph_past_the_limits_fails() {
    let small = CallableLimits { size: 1, ..LIMITS };
    let entry = "beside(plain<2>, s)";
    assert_eq!(
        unmade_under(small, "", entry),
        ["admission.graph_unmade SVC-11 `beside(plain<2>, s)`"]
    );
    assert_eq!(
        unmade("", entry),
        ["admission.not_bound SVC-11 `quotes(s)`"]
    );
}

/// FN-17, SVC-11 item 7: an earlier instance spends the budget. The
/// service report names the crossing call and the pass-wide limit.
#[test]
fn a_service_call_past_the_total_copy_limit_reports_the_budget() {
    let text = format!(
        "{UNMADE}fn earlier(s: str) -> f64 => once(plain<2>, s)\n\
         fn entry(s: str) -> f64 => beside(plain<3>, s)\n\
         test t {{ let seen = eval entry([\"x\"]) }}\n"
    );
    let (sources, program) = analysed(&[("m.hgl", &text)]);
    let mut diagnostics = Diagnostics::new();
    let limits = CallableLimits { total: 7, ..LIMITS };
    crate::admit(&program, limits, &mut diagnostics);
    let [report] = diagnostics.as_slice() else {
        panic!("{diagnostics:?}");
    };
    assert_eq!(report.code.as_str(), "admission.graph_unmade");
    let at = report.primary;
    assert_eq!(sources.file(at.file).slice(at.span), "beside(plain<3>, s)");
    assert_eq!(
        report.notes,
        ["specializing this call would take the total above 7 copied nodes"]
    );
}

/// SVC-11 item 8: "Admission fails where two bound adaptors serve one
/// instance".
#[test]
fn two_adaptors_of_one_instance_fail() {
    let failed = live("bind market::fix\n", "bind market::fix\nbind market::fix\n");
    let first = &failed[0];
    assert!(
        first.starts_with("admission.bound_twice SVC-11 `bind market::fix`: `fix` serves"),
        "{failed:#?}"
    );
    assert!(first.contains("the default instance of `ticks`"), "{first}");
}

/// SVC-28: "Only a native adaptor cannot run in simulation". SVC-11 item 8
/// holds beside it.
#[test]
fn a_native_adaptor_in_a_simulation_fails() {
    let bind = "bind socket{host: \"wire.example\"}";
    let wire = with(WIRE, "bind echo", bind);
    assert_eq!(
        failures(&[(wire.0, &wire.1)]),
        [format!(
            "admission.native_simulated SVC-28 `{bind}`: `socket` is a native adaptor, and a run \
             written `eval` binds none"
        )]
    );
    let both = with(WIRE, "bind echo", &format!("bind echo\n    {bind}"));
    let failed = failures(&[(both.0, &both.1)]);
    assert_eq!(failed.len(), 2, "{failed:#?}");
    assert!(
        failed[1].starts_with("admission.bound_twice SVC-11"),
        "{failed:#?}"
    );
}

/// An application of the model that runs in simulation.
#[test]
fn an_application_written_eval_binds_no_native_adaptor() {
    let failed = live("run market::strategy()", "eval market::strategy()");
    assert_eq!(failed.len(), 2, "each native `bind`: {failed:#?}");
    assert!(
        failed
            .iter()
            .all(|line| line.starts_with("admission.native_simulated"))
    );
}

/// SVC-16 item 4: "`max_burst` is at most the `max_pending` that the
/// channel's binding writes". One that none writes is compared with
/// nothing, and one that an option gives is known here.
#[test]
fn a_burst_above_what_may_be_pending_fails() {
    let limited = |burst: &str| {
        let market = with(
            MARKET,
            "burst(fix_channel(",
            &format!("{burst}(fix_channel("),
        );
        let market = market.1.replace(
            "adaptor fix serves",
            "adaptor fix{most: i64 = 20_000} serves",
        );
        (MARKET.0, market)
    };
    let market = limited("burst{max_burst: 20_000}");
    assert_eq!(
        failures(&[(market.0, &market.1), LIVE]),
        [
            "admission.max_burst SVC-16 `20_000`: `max_burst` is 20000, above the `max_pending` of \
          10000 that the default instance of `fix_channel` is bound with"
        ]
    );
    let market = limited("burst{max_burst: 10_000}");
    assert!(failures(&[(market.0, &market.1), LIVE]).is_empty());
    let market = limited("burst{max_burst: most}");
    let failed = failures(&[(market.0, &market.1), LIVE]);
    assert_eq!(failed.len(), 1, "the default of an option: {failed:#?}");
    let given = with(LIVE, "bind market::fix\n", "bind market::fix{most: 5}\n");
    assert!(failures(&[(market.0, &market.1), (given.0, &given.1)]).is_empty());
    let given = with(LIVE, "bind market::fix\n", "bind market::fix{most: 0}\n");
    let failed = failures(&[(market.0, &market.1), (given.0, &given.1)]);
    assert_eq!(
        failed,
        ["channel.receiving SVC-16 `most`: `max_burst` is more than zero, and this is 0"]
    );
}

/// SVC-16 item 4: the skipped call still checks a written queue limit
/// even when the live call of the same channel has no burst limit.
#[test]
fn a_skipped_burst_checks_the_bound_servers_limit() {
    let market = with(
        MARKET,
        "    let msgs = burst(",
        "    while false { let unused = burst{max_burst: 20_000}(fix_channel(outbound(place.requests, quotes.keys))) }\n    let msgs = burst(",
    );
    let failed = failures(&[(market.0, &market.1), LIVE]);
    assert_eq!(failed.len(), 1, "{failed:#?}");
    assert!(
        failed[0].starts_with("admission.max_burst SVC-16 `20_000`"),
        "{failed:#?}"
    );
}

/// SVC-3 item 2, SVC-16 item 4: a written queue limit makes an
/// otherwise skipped path necessary for comparison.
#[test]
fn a_skipped_burst_must_resolve_which_queue_limit_applies() {
    let market = with(
        MARKET,
        "export adaptor fix serves ticks, quotes, place {",
        r#"const fn same<T>(value: T) -> T => value
const UNKNOWN: str = same("venue.a")
export adaptor fix serves ticks, quotes, place {
    while false {
        let skipped = burst{max_burst: 2}(fix_channel{path: UNKNOWN}(outbound(place.requests, quotes.keys)))
    }"#,
    );
    let failed = failures(&[(market.0, &market.1), LIVE]);
    assert_eq!(failed, [PATH_UNREAD.replace("VENUE", "UNKNOWN")]);
}

/// SVC-13 item 4: "An instance of a channel has at most one caller", two
/// bindings of one adaptor among them.
#[test]
fn two_callers_of_one_channel_instance_fail() {
    let text = r#"module m
feed heard() -> i64
channel wire(send: i64) -> i64
adaptor listener serves heard { heard = wire{path: "x"}(7) }
adaptor echo serves wire { wire = wire.send }
test t {
    bind listener
    bind listener at "b"
    bind echo at "x"
    assert eval heard() == [_, 7]
}
"#;
    assert_eq!(
        failures(&[("m.hgl", text)]),
        [
            "admission.channel_callers SVC-13 `bind listener at \"b\"`: two adaptor graphs call \
          `wire` at \"x\", and a channel's instance has at most one caller"
        ]
    );
}

/// The generic interface and adaptors of SVC-3b.
const GENERIC: &str = r#"module m
subscribe latest<T>(key: str) -> T
fn all<T>(keys: set<str>) -> dict<str, T> { when { } }
adaptor store<T> serves latest<T> { latest = all<T>(latest.keys) }
adaptor counts serves latest<i64> { latest = all<i64>(latest.keys) }
adaptor sums<T> serves latest<T> requires T in {i64, f64} { latest = all<T>(latest.keys) }
fn both() -> i64 {
    let f = latest<f64>("a")
    return latest<i64>("a")
}
fn text() -> str => latest<str>("a")
"#;

/// The failures of `GENERIC` with a test of `binds` that evaluates `entry`.
fn generic(binds: &str, entry: &str) -> Vec<String> {
    let text = format!("{GENERIC}test t {{\n{binds}\n    let seen = eval {entry}()\n}}\n");
    failures(&[("m.hgl", &text)])
}

/// SVC-3b items 4 to 6: a generic binding has one graph for each set of
/// generic arguments in use, and one written for the arguments specialises.
#[test]
fn a_generic_binding_has_a_graph_for_each_use() {
    let file =
        |binds: &str| format!("{GENERIC}test t {{\n{binds}\n    let seen = eval both()\n}}\n");
    let named = |lowered: &Lowered| -> Vec<(String, bool)> {
        let plan = only(lowered);
        let names = instances(lowered);
        let graphs = plan.graphs.iter().flat_map(|graph| {
            let generic = plan.bindings[graph.binding].generic;
            assert!(matches!(graph.body, Some(BodyId::Instance(_))) == generic);
            graph
                .serves
                .iter()
                .map(move |served| (served.instance, generic))
        });
        graphs
            .map(|(instance, generic)| (names[instance].clone(), generic))
            .collect()
    };
    planned(&[("m.hgl", &file("    bind store"))], |lowered| {
        assert_eq!(
            named(lowered),
            [
                ("latest<f64>".to_string(), true),
                ("latest<i64>".to_string(), true)
            ]
        );
    });
    planned(
        &[("m.hgl", &file("    bind store\n    bind counts"))],
        |lowered| {
            assert_eq!(
                named(lowered),
                [
                    ("latest<i64>".to_string(), false),
                    ("latest<f64>".to_string(), true)
                ]
            );
        },
    );
}

/// SVC-3b items 2 and 5: two structs of one name, of two modules, are two
/// generic arguments, and the generic binding has a graph for each
/// (hgl-compiler#2795).
#[test]
fn a_generic_binding_tells_structs_of_one_name_apart() {
    let files = [
        ("a.hgl", "module a\nexport struct Tag { x: i64 }\n"),
        ("b.hgl", "module b\nexport struct Tag { x: i64 }\n"),
        ("m.hgl", SAME_NAME),
    ];
    planned(&files, |lowered| {
        let plan = only(lowered);
        let program = &lowered.program;
        let relays: Vec<_> = plan
            .graphs
            .iter()
            .enumerate()
            .filter(|(_, graph)| plan.bindings[graph.binding].generic)
            .collect();
        assert_eq!(relays.len(), 2);
        for (position, relay) in &relays {
            // `raw` is called with the arguments that `price` is served with.
            let served = &lowered.services.instances()[relay.serves[0].instance];
            let Some(BodyId::Instance(body)) = relay.body else {
                panic!("a body of its own")
            };
            let sites = lowered.services.sites(BodyId::Instance(body));
            let clients = &sites.expect("its calls").clients;
            let [client] = &clients[..] else {
                panic!("graph {position} calls `raw` once")
            };
            let called = &lowered.services.instances()[client.instance];
            assert_eq!(called.generics, served.generics, "graph {position}");
            assert_eq!(
                program.modules[called.interface.0].declarations[called.interface.1].name,
                "raw"
            );
        }
        assert_ne!(relays[0].1.body, relays[1].1.body);
    });
}

/// SVC-3b: "Under `bind store<f64>` alone, `latest<str>("a")` is called and
/// not bound". Item 6: two bindings for the same arguments, or two generic
/// ones, are two adaptors serving one instance.
#[test]
fn a_generic_interface_is_admitted_by_its_arguments() {
    assert_eq!(
        generic("    bind store<f64>", "text"),
        [
            "admission.not_bound SVC-11 `latest<str>(\"a\")`: the default instance of `latest<str>` \
          is called, and no `bind` of the run serves it"
        ]
    );
    let failed = generic("    bind counts\n    bind store<i64>", "both");
    assert!(
        failed[0].starts_with("admission.bound_twice SVC-11 `bind store<i64>`"),
        "{failed:#?}"
    );
    assert_eq!(
        generic("    bind store\n    bind sums", "both"),
        [
            "admission.bound_twice SVC-3b `bind sums`: this `bind` of `sums` serves every \
          instantiation of `latest`, and so does another"
        ]
    );
    assert!(generic("    bind store\n    bind sums at \"b\"", "both").is_empty());
}

/// SVC-35: generic arguments that the adaptor bound does not admit leave
/// the instance that binding's, "and it passes to no other adaptor".
#[test]
fn arguments_that_a_generic_binding_does_not_admit_fail() {
    assert!(generic("    bind sums", "both").is_empty());
    let failed = generic("    bind sums", "text");
    assert_eq!(failed.len(), 1, "{failed:#?}");
    assert!(
        failed[0].starts_with("requires.unmet GEN-3 `sums`"),
        "{failed:#?}"
    );
}

/// SVC-35: "a run under `bind both` that calls `first<bool>()` alone fails
/// admission: a `bool` has no `+`, which `sums` asks for".
#[test]
fn what_a_served_interface_asks_of_an_operator_is_met_by_the_instance() {
    let run = |ty: &str| {
        let text = format!(
            "module m
feed first<T>() -> T
feed sums<T>() -> T requires add_(T, T) -> T
fn quiet<R>(x: i64) -> R {{ when valid(x) {{ }} }}
adaptor both<T> serves first<T>, sums<T> {{
    first = quiet(1)
    sums = quiet(1)
}}
fn read() -> {ty} => first<{ty}>()
test t {{
    bind both
    let seen = eval read()
}}
"
        );
        failures(&[("m.hgl", &text)])
    };
    assert!(run("i64").is_empty());
    let failed = run("bool");
    assert_eq!(failed.len(), 1, "{failed:#?}");
    assert!(failed[0].starts_with("requires.unmet"), "{failed:#?}");
}

/// GEN-13: a generic binding whose graph uses it again, for arguments that
/// grow each time, ends in a report at the `bind`.
#[test]
fn a_generic_binding_that_never_ends_fails() {
    let declared = [
        "feed latest<const N: i64>() -> i64
fn made(x: i64) -> i64 => x
adaptor store<const N: i64> serves latest<N> { latest = made(latest<N + 1>()) }
fn first() -> i64 => latest<0>()",
        "feed latest<T>() -> T
fn made<T>(x: list<T, 1>) -> T => x[0]
adaptor store<T> serves latest<T> { latest = made<T>(latest<list<T, 1>>()) }
fn first() -> i64 => latest<i64>()",
    ];
    for declared in declared {
        let text = format!(
            "module m\n{declared}\ntest t {{\n    bind store\n    let seen = eval first()\n}}\n"
        );
        let failed = failures(&[("m.hgl", &text)]);
        assert_eq!(failed.len(), 1, "{failed:#?}");
        assert!(
            failed[0].starts_with("generic.instance_limit GEN-13 `bind store`"),
            "{failed:#?}"
        );
    }
}

/// SVC-11 item 7, SVC-13 item 2, CTRL-15: only the source of a
/// zero-pass loop is composed. No call here needs a server.
#[test]
fn empty_loops_need_no_channel_binding() {
    let text = r#"module m
channel wire(send: i64) -> i64
feed heard() -> i64
adaptor idle serves heard {
    let off = false
    while off { let skipped = wire(1) }
    for i in 3..<2 { let skipped = wire(i) }
    let empty = [for i in 0..<0: wire(i)]
    heard = 5
}
test t {
    bind idle
    let seen = eval heard()
}
"#;
    planned(&[("m.hgl", text)], |lowered| {
        let body = declared(lowered.program, "m", "idle");
        assert!(lowered.services.sites(body).unwrap().channels.is_empty());
    });
}

/// CTRL-10, CTRL-15, SVC-11 item 7: a false guard may still call a
/// channel. Its body needs no binding.
#[test]
fn a_false_guard_keeps_its_own_channel_call() {
    let text = r#"module m
channel wire(send: i64) -> i64
channel sink(send: i64)
feed heard() -> i64
adaptor idle serves heard {
    while ({
        let first = wire(1)
        false
    }) { sink(1) }
    heard = 5
}
adaptor echo serves wire { wire = wire.send }
test t {
    bind idle
    bind echo
    let seen = eval heard()
}
"#;
    let negated = text
        .replace("while ({", "while !({")
        .replace("        false", "        true");
    for source in [text, &negated] {
        planned(&[("m.hgl", source)], |lowered| {
            let plan = only(lowered);
            assert_eq!(plan.sends.len(), 1);
            assert_eq!(instances(lowered)[plan.sends[0].instance], "wire");
        });
    }
}

/// SVC-16 items 2 and 3: an option must give a positive bound even
/// when no pass of the loop calls the channel.
#[test]
fn skipped_calls_still_check_the_written_burst_bound() {
    for skipped in [
        "while false { let unused = TAKE }",
        "for i in 0..<0 { let unused = TAKE }",
        "let unused = [for i in 0..<0: TAKE]",
    ] {
        let text = r#"module m
channel ticks() -> i64
feed heard() -> i64
adaptor idle{most: i64} serves heard {
    SKIPPED
    heard = 5
}
test t {
    bind idle{most: 0}
    let seen = eval heard()
}
"#
        .replace("SKIPPED", skipped)
        .replace("TAKE", "burst{max_burst: most}(ticks())");
        assert_eq!(
            failures(&[("m.hgl", &text)]),
            ["channel.receiving SVC-16 `most`: `max_burst` is more than zero, and this is 0"],
            "{skipped}"
        );
    }
}

/// SVC-13 item 2, SVC-40 item 1: a call in a loop that the source does not
/// count is left to the building of the graph, and one in a temporal child
/// is one call. A loop that a generic argument counts is counted here.
#[test]
fn channel_calls_are_counted_as_composed() {
    let text = |generics: &str, passes: &str, bind: &str| {
        format!(
            r#"module m
feed heard<const N: i64>() -> i64
feed open() -> bool
channel wire(send: i64) -> i64
channel other() -> i64
adaptor listener<const N: i64>{{times: i64 = 1}} serves heard<N> {{
    for i in 0..<{passes} {{ let got = wire(i) }}
    let open = other() > 0
    heard = if open {{ wire2(7) }}
}}
channel wire2(send: i64) -> i64
adaptor echo serves wire {{ wire = wire.send }}
adaptor echo2 serves wire2 {{ wire2 = wire2.send }}
adaptor one serves other {{ other = 1 }}
test t {{
    bind {bind}
    bind echo
    bind echo2
    bind one
    let seen = eval heard<{generics}>()
}}
"#
        )
    };
    planned(&[("m.hgl", &text("1", "times", "listener"))], |lowered| {
        let plan = only(lowered);
        let body = plan
            .graphs
            .last()
            .and_then(|graph| graph.body)
            .expect("a body");
        let sites = lowered.services.sites(body).expect("its calls");
        let seen: Vec<_> = sites
            .channels
            .iter()
            .map(|call| {
                (
                    call.composed,
                    call.child.map(|child| sites.children[child].kind),
                )
            })
            .collect();
        assert_eq!(
            seen,
            [
                (Composed::CountedAtConstruction, None),
                (Composed::Once, None),
                (Composed::Once, Some(ChildKind::If)),
            ]
        );
    });
    let two = text("2", "N", "listener");
    let failed = failures(&[("m.hgl", &two)]);
    assert_eq!(failed.len(), 1, "{failed:#?}");
    assert!(
        failed[0].starts_with("channel.call SVC-13 `wire(i)`"),
        "{failed:#?}"
    );
}

/// CTRL-2, CTRL-14: what a temporal child composes at any depth is listed
/// with it, what follows a branch that returns among it.
#[test]
fn a_child_lists_the_instances_it_reaches() {
    let text = r#"module m
feed a() -> i64
feed b() -> i64
feed c() -> i64
subscribe d(symbol: i64) -> i64
fn deep() -> i64 => b()
fn picks(on: bool) -> i64 {
    let first = a()
    if on { return deep() }
    return c()
}
fn each(items: dict<str, i64>) -> dict<str, i64> => map(d, items)
fn nested(items: dict<str, i64>) -> dict<str, i64> => map(fn(x: i64) => d(x) + a(), items)
const LIVE: bool = true
fn selected(items: dict<str, i64>) -> dict<str, i64> {
    let chosen = LIVE
    return map(fn(x: i64) => if chosen { d(x) } else { a() }, items)
}
"#;
    planned(&[("m.hgl", text)], |lowered| {
        let names = instances(lowered);
        let of = |name: &str| {
            let sites = lowered.services.sites(declared(lowered.program, "m", name));
            let sites = sites.expect("a graph");
            let named = |all: &std::collections::BTreeSet<usize>| {
                let mut all: Vec<_> = all.iter().map(|&one| names[one].as_str()).collect();
                all.sort_unstable();
                all.join(" ")
            };
            let children = sites.children.iter();
            let children: Vec<String> = children
                .map(|child| format!("{:?}: {}", child.kind, named(&child.reaches)))
                .collect();
            (named(&sites.reaches), children)
        };
        assert_eq!(of("deep"), ("b".to_string(), vec![]));
        assert_eq!(
            of("picks"),
            ("a b c".to_string(), vec!["If: b c".to_string()])
        );
        assert_eq!(of("each"), ("d".to_string(), vec!["Map: d".to_string()]));
        // CTRL-1 and FN-14 select the branch through an immutable capture.
        assert_eq!(
            of("selected"),
            ("d".to_string(), vec!["Map: d".to_string()])
        );
        assert_eq!(
            of("nested"),
            ("a d".to_string(), vec!["Map: a d".to_string()])
        );
    });
}

/// SVC-3, SVC-3a: a call names its instance by number wherever its body is
/// used, a service given as a function among them.
#[test]
fn a_call_names_its_instance() {
    let text = r#"module m
subscribe quotes(symbol: str) -> f64
fn once(f: fn(str) -> f64, s: str) -> f64 => f(s)
fn plain(s: str) -> f64 => quotes{path: "b"}(s)
fn given(s: str) -> f64 => once(quotes{path: "b"}, s)
"#;
    planned(&[("m.hgl", text)], |lowered| {
        let program = lowered.program;
        let mut found = Vec::new();
        let mut visit = |value: &Expr| {
            if let ExprKind::Call {
                callee, arguments, ..
            } = &value.kind
            {
                found.extend(lowered.services.named(program, callee, arguments));
            }
        };
        walk_statements(&body(program, "m", "plain").statements, &mut visit);
        let module = program.module_index("m").expect("module m");
        let once = declaration(&program.modules[module], "once");
        let made = lowered.instances.declared(module, once);
        walk_statements(&made[0].body.statements, &mut visit);
        assert_eq!(found, [0, 0]);
        assert_eq!(instances(lowered), ["quotes at b"]);
    });
}

/// SVC-9, SVC-17, SVC-49: what an adaptor reads and assigns, with the
/// statement that holds each value.
#[test]
fn what_an_adaptor_assigns_is_told_apart() {
    let text = r#"module m
feed heard() -> i64
channel wire(send: i64) -> i64
channel next(send: i64) -> i64
fn linked(status: channel_status) -> result<channel_status, error> { when { } }
adaptor relay serves heard, wire {
    heard = 1
    wire = next(wire.send)
    wire.status = linked(next.status)
}
"#;
    planned(&[("m.hgl", text)], |lowered| {
        let relay = declared(lowered.program, "m", "relay");
        let sites = lowered.services.sites(relay).expect("a graph");
        let outputs: Vec<String> = sites
            .outputs
            .iter()
            .map(|output| format!("{:?} {}", output.kind, output.statement))
            .collect();
        assert_eq!(outputs, ["Service 0", "Channel 1", "Status 2"]);
        let inputs: Vec<_> = sites.inputs.iter().map(|input| input.member).collect();
        assert_eq!(inputs, [ServiceMember::Sent, ServiceMember::Status]);
    });
}

/// SVC-49 item 8: "In an adaptor that serves `wire` and calls it at another
/// path (SVC-12), `wire.status = link` sets the status of the instance it
/// serves, and a read of `wire.status` is of the instance it calls".
#[test]
fn a_channel_served_and_called_is_two_instances() {
    let text = r#"module m
feed heard() -> i64
channel wire(send: i64) -> i64
adaptor listener serves heard { heard = wire(7) }
adaptor relay serves wire { wire = wire{path: "far"}(wire.send) }
adaptor echo serves wire { wire = wire.send }
fn listened() -> i64 => heard()
test relayed {
    bind listener
    bind relay
    bind echo at "far"
    assert eval listened() == [_, 7]
}
"#;
    planned(&[("m.hgl", text)], |lowered| {
        let plan = only(lowered);
        let names = instances(lowered);
        let module = lowered.program.module_index("m").expect("module m");
        let wire = (
            module,
            declaration(&lowered.program.modules[module], "wire"),
        );
        let found: Vec<(Option<&str>, Option<&str>)> = (0..plan.graphs.len())
            .map(|graph| {
                let served = plan.served_in(graph, wire);
                let called = plan.called_in(graph, wire, &lowered.services);
                (
                    served.map(|instance| names[instance].as_str()),
                    called.map(|instance| names[instance].as_str()),
                )
            })
            .collect();
        let (near, far) = (Some("wire"), Some("wire at far"));
        assert_eq!(found, [(None, near), (near, far), (far, None)]);
    });
}

/// SVC-35, GEN-7, SVC-13: an unmade bound adaptor that calls no service still
/// checks `GEN-7` body obligations and channel call sites (hgl-compiler#3054).
#[test]
fn an_unmade_bound_adaptor_checks_gen7_body_and_channel_sites() {
    let gen7 = |header: &str, ty: &str, arg: &str, body_call: &str, footer: &str| {
        format!(
            r#"{header}
const fn same<T>(value: T) -> T => value
const N: i64 = same(2)
feed numbers<T, const K: i64>() -> T
fn quiet<R>(x: i64) -> R {{ when valid(x) {{ }} }}
const fn need_add<U>() -> i64 requires add_(U, U) -> U => 1
const fn mid<V>() -> i64 => need_add<V>()
adaptor bad<T, const K: i64> serves numbers<T, K> {{
    let checked = {body_call}
    numbers = quiet(checked + K)
}}
fn entry() -> {ty} => numbers<{ty}, {arg}>()
{footer}
"#
        )
    };
    let in_test = (
        "module m",
        "test t {\n    bind bad\n    let seen = eval entry()\n}",
    );
    let in_app = ("application m", "bind bad\neval entry()");

    // Rejected `GEN-7` body in an unmade bound adaptor (direct and indirect,
    // test and application), plus made generic binding in an application.
    for (arg, call, (header, footer)) in [
        ("N + 1", "need_add<T>()", in_test),
        ("N + 1", "mid<T>()", in_test),
        ("N + 1", "need_add<T>()", in_app),
        ("2", "need_add<T>()", in_app),
    ] {
        let text = gen7(header, "bool", arg, call, footer);
        let failed = failures(&[("m.hgl", &text)]);
        assert_eq!(failed.len(), 1, "{header} {arg} {call}: {failed:#?}");
        assert!(
            failed[0].starts_with("requires.unmet"),
            "{header} {arg} {call}: {failed:#?}"
        );
    }

    // Valid generic arguments pass `hgl check` even when the adaptor is unmade.
    for (header, footer) in [in_test, in_app] {
        let text = gen7(header, "i64", "N + 1", "need_add<T>()", footer);
        let failed = failures(&[("m.hgl", &text)]);
        assert!(failed.is_empty(), "{header}: {failed:#?}");
    }

    // SVC-13 item 2: channel call sites are checked on unmade and explicit
    // generic adaptor bindings alike.
    let channels = |bind: &str, arg: &str| {
        format!(
            r#"module m
const fn same<T>(value: T) -> T => value
const N: i64 = same(2)
feed heard<const K: i64, const M: i64>() -> i64
channel wire(send: i64) -> i64
adaptor repeated<const K: i64, const M: i64> serves heard<K, M> {{
    for i in 0..<K {{ let got = wire(i) }}
    heard = M
}}
adaptor echo serves wire {{ wire = wire.send }}
test t {{
    bind {bind}
    bind echo
    let seen = eval heard<{arg}>()
}}
"#
        )
    };
    for (bind, arg) in [
        ("repeated", "2, N + 1"),
        ("repeated<2, N + 1>", "2, N + 1"),
        ("repeated<2, 1>", "2, 1"),
    ] {
        let failed = failures(&[("m.hgl", &channels(bind, arg))]);
        assert_eq!(failed.len(), 1, "{bind} <{arg}>: {failed:#?}");
        assert!(
            failed[0].starts_with("channel.call SVC-13 `wire(i)`"),
            "{bind} <{arg}>: {failed:#?}"
        );
    }
    let unmade_channel = failures(&[("m.hgl", &channels("repeated", "1, N + 1"))]);
    assert_eq!(unmade_channel.len(), 1, "{unmade_channel:#?}");
    assert!(
        unmade_channel[0].starts_with("admission.graph_unmade SVC-11 `bind repeated`"),
        "{unmade_channel:#?}"
    );
}

/// A program with no service has no plan, and is lowered as before.
#[test]
fn a_program_with_no_service_has_no_plan() {
    planned(
        &[("m.hgl", "module m\nfn f(a: i64) -> i64 => a\n")],
        |lowered| {
            assert!(lowered.services.is_empty());
            let module = lowered.program.module("m").expect("module m");
            assert!(matches!(module.details[0], Detail::Callable(_)));
        },
    );
}

/// SVC-11 item 7, MAP-10, #2984: what the function given to a map with no result
/// calls of services is called in the run, by key and by position, at any depth
/// and in an instance of its own.
#[test]
fn a_client_in_a_map_with_no_result_is_held_to_its_bind() {
    const TEXT: &str = r#"module m
publish audit(event: i64)
feed seen() -> i64
fn total(events: dict<requestor_id, i64>) -> i64 { when modified(events) { return 1 } }
adaptor journal serves audit, seen { seen = total(audit.event) }
fn told<T>(value: T) { audit(1) }
fn row(items: dict<str, i64>) { map(told<i64>, items) }
"#;
    for (ty, call, at) in [
        ("dict<str, i64>", "map(audit, xs)", "audit"),
        ("list<i64>", "map(audit, xs)", "audit"),
        ("dict<str, i64>", "map(told<i64>, xs)", "audit(1)"),
        ("list<i64>", "map(fn(x: i64) { told(x) }, xs)", "audit(1)"),
        ("dict<str, dict<str, i64>>", "map(row, xs)", "audit(1)"),
    ] {
        let failed = |bind: &str| {
            let text = format!(
                "{TEXT}fn entry(xs: {ty}) {{ {call} }}\n\
                 test t {{\n{bind}    eval entry([])\n}}\n"
            );
            reported(&[("m.hgl", &text)], |program, diagnostics| {
                crate::admit(program, LIMITS, diagnostics);
            })
        };
        let told = failed("");
        assert_eq!(told.len(), 1, "{call}: {told:?}");
        assert!(
            told[0].starts_with(&format!("admission.not_bound SVC-11 `{at}`")),
            "{call}: {told:?}"
        );
        assert_eq!(failed("    bind journal\n"), Vec::<String>::new(), "{call}");
    }
}

/// SVC-11 item 7, FN-17, MAP-2: a run calls what the function given to a map
/// calls, also where the map hands on a constant that the function reads, or
/// another function that it calls.
#[test]
fn a_client_behind_what_a_map_hands_on_is_held_to_its_bind() {
    const TEXT: &str = r#"module m
publish audit(event: f64)
adaptor journal serves audit { }
fn step<T>(x: T, const venue: str) -> T {
    audit{path: venue}(1.0)
    return x
}
fn tell<T>(x: T, const venue: str) { audit{path: venue}(1.0) }
fn emit<T>(x: T) -> T {
    audit(1.0)
    return x
}
fn apply<T>(x: T, g: fn(T) -> T) -> T => g(x)
fn sum<T>(a: T, b: T) -> T {
    audit(1.0)
    return a
}
"#;
    const PATH: (&str, &str) = ("audit{path: venue}(1.0)", "bind journal at \"desk\"");
    const PLAIN: (&str, &str) = ("audit(1.0)", "bind journal");
    let mut wrong = Vec::new();
    for ty in ["list<f64, 2>", "list<f64>", "dict<str, f64>"] {
        for (call, result, (at, bind)) in [
            ("map(step<f64>, xs, \"desk\")", ty, PATH),
            ("map(tell<f64>, xs, \"desk\")", "", PATH),
            ("map(emit<f64>, xs)", ty, PLAIN),
            ("map(apply<f64>, xs, emit<f64>)", ty, PLAIN),
            (
                "map(fn(x: f64, g: fn(f64) -> f64) => g(x), xs, emit<f64>)",
                ty,
                PLAIN,
            ),
            (
                "map(fn(x: f64, g: fn(f64) -> f64) => apply(x, g), xs, emit<f64>)",
                ty,
                PLAIN,
            ),
        ] {
            let arrow = if result.is_empty() { "" } else { " -> " };
            let failed = |bind: &str| {
                let text = format!(
                    "{TEXT}fn entry(xs: {ty}){arrow}{result} {{ {call} }}\n\
                     test t {{\n    {bind}\n    eval entry([])\n}}\n"
                );
                failures(&[("m.hgl", &text)])
            };
            let told = failed("");
            let expected = format!("admission.not_bound SVC-11 `{at}`");
            if told.len() != 1 || !told[0].starts_with(&expected) {
                wrong.push(format!("{ty} {call}, not bound: {told:?}"));
            }
            let told = failed(bind);
            if !told.is_empty() {
                wrong.push(format!("{ty} {call}, bound: {told:?}"));
            }
        }
    }
    for (ty, laws) in [
        ("list<f64, 2>", "associative: true"),
        ("list<f64>", "associative: true"),
        ("dict<str, f64>", "associative: true, commutative: true"),
    ] {
        let text = format!(
            "{TEXT}fn entry(xs: {ty}) -> f64 => reduce{{{laws}}}(sum<f64>, xs, 0.0)\n\
             test t {{ eval entry([]) }}\n"
        );
        let told = failures(&[("m.hgl", &text)]);
        if told.len() != 1 || !told[0].starts_with("admission.not_bound SVC-11 `audit(1.0)`") {
            wrong.push(format!("{ty} reduce, not bound: {told:?}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// The printed services of `text`, a module `m` that lowers.
fn dumped(text: &str) -> String {
    let (sources, program) = analysed(&[("m.hgl", text)]);
    let mut diagnostics = Diagnostics::new();
    let lowered = crate::lower(&program, LIMITS, PASSES, &mut diagnostics);
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    printed(&sources, &lowered)
}

/// The lines of `dump` for the body `name` of module `m`, where it has any.
fn section<'d>(dump: &'d str, name: &str) -> Option<&'d str> {
    let (_, after) = dump.split_once(&format!("--- body m::{name}\n"))?;
    after.split("--- ").next()
}

/// SVC-9, #1997: an adaptor that no run binds is printed, in a program that
/// names no instance.
#[test]
fn an_adaptor_with_no_instance_named_is_printed() {
    let dump = dumped(
        "module m
subscribe quotes(symbol: str) -> f64
fn all(keys: set<str>) -> dict<str, f64> { when { } }
adaptor fix serves quotes { quotes = all(quotes.keys) }
",
    );
    assert!(dump.starts_with("=== services 0\n"), "{dump}");
    let fix = section(&dump, "fix").unwrap_or_else(|| panic!("the body of fix: {dump}"));
    assert!(
        fix.contains("  reads m::quotes.keys `quotes.keys`"),
        "{fix}"
    );
    assert!(fix.contains("  assigns Service m::quotes "), "{fix}");
}

/// SVC-3 item 2, UNIT-13: a body whose one call names no instance that is
/// known is printed with what is not known, and so is a call of it.
#[test]
fn a_call_that_names_no_known_instance_is_printed() {
    let run = "fn entry(s: str) -> f64 => quotes(s)
test t {
    bind fix
    let seen = eval entry([\"x\"])
}
";
    let dump = dumped(&format!(
        "{UNREAD}fn mixed(s: str) -> f64 => quotes(s) + deep(s)\n{run}"
    ));
    let deep = section(&dump, "deep").unwrap_or_else(|| panic!("the body of deep: {dump}"));
    assert!(deep.contains("  path not known `VENUE`"), "{deep}");
    let mixed = section(&dump, "mixed").unwrap_or_else(|| panic!("the body of mixed: {dump}"));
    assert!(mixed.contains("  client of #"), "{mixed}");
    assert_eq!(mixed.matches("  composes m::deep `deep(s)`").count(), 1);
    // A helper that reaches no service has nothing to print.
    assert!(section(&dump, "once").is_none(), "{dump}");

    let dump = dumped(&format!("{UNMADE}{run}"));
    let picked = section(&dump, "picked").unwrap_or_else(|| panic!("the body of picked: {dump}"));
    assert!(
        picked.contains("  no instance of m::times (Argument) `times<N + 1>(s)`"),
        "{picked}"
    );
}

/// GEN-39c, GEN-40: what each run chooses for a mesh or a dispatch is no
/// unknown of a body. One with no more than such a call is not printed among
/// the services, and a program with no more has none to print.
#[test]
fn a_choice_of_each_run_is_not_printed_as_unknown() {
    let choices = "mesh price(id: str) -> result<f64, error> => ok(1.0)
fn read(o: result<f64, error>) -> f64 { when valid(o) { return 1.0 } }
fn asks(s: str) -> f64 => read(price(s))
abstract struct Shape { id: str }
struct Round : Shape {}
dispatch worth(what: atomic<Shape>) -> f64
impl fn worth(what: atomic<Round>) -> f64 => 1.0
fn weighs(what: atomic<Shape>) -> f64 => worth(what)
";
    let dump = dumped(&format!("{UNREAD}{choices}"));
    assert!(section(&dump, "deep").is_some(), "{dump}");
    for name in ["asks", "weighs"] {
        assert!(section(&dump, name).is_none(), "{name}: {dump}");
    }

    let text = format!("module m\n{choices}");
    planned(&[("m.hgl", &text)], |lowered| {
        let printed = crate::print::lowered(lowered);
        assert!(!printed.contains("=== services"), "{printed}");
    });
}

/// MESH-8 item 3, SVC-11 item 7. An instance that cannot be made
/// leaves a service call unknown even when only a candidate makes it.
#[test]
fn an_unmade_mesh_candidate_or_caller_may_need_a_binding() {
    let source = format!(
        r#"{UNMADE}
mesh price<const K: i64>(s: str) -> result<f64, error>
impl fn price<const K: i64>(s: str) -> result<f64, error> => ok(quotes(s) * K)
fn wrapper<const K: i64>(s: str) -> result<f64, error> => price<K>(s)
adaptor reader<const K: i64> serves lots<K> {{
    let got = price<K>("a")
    lots = all(lots.keys)
}}
"#
    );
    for (bind, call, at) in [
        ("", "price<N + 1>(s)", "price<N + 1>(s)"),
        ("", "wrapper<N + 1>(s)", "wrapper<N + 1>(s)"),
        ("bind reader<N + 1>", "price<2>(s)", "bind reader<N + 1>"),
    ] {
        let text = format!(
            r#"{source}
fn entry(s: str) -> result<f64, error> => {call}
test t {{
    bind fix
    {bind}
    let seen = eval entry(["a"])
}}
"#
        );
        let found = failures(&[("m.hgl", &text)]);
        assert_eq!(found.len(), 1, "{at}: {found:?}");
        assert!(
            found[0].starts_with(&format!("admission.graph_unmade SVC-11 `{at}`")),
            "{found:?}"
        );
    }
}

/// GEN-39c, SVC-11 item 7. A dispatch candidate with no instance is
/// checked for possible clients just like a mesh candidate.
#[test]
fn an_unmade_dispatch_candidate_keeps_its_service_obligation() {
    let text = format!(
        r#"{UNMADE}
abstract struct Instrument {{ id: str }}
struct Share : Instrument {{}}
dispatch worth<const K: i64>(what: atomic<Instrument>) -> f64
impl fn worth<const K: i64>(what: atomic<Share>) -> f64 => quotes(what.id) * K
fn entry(what: atomic<Instrument>) -> f64 => worth<N + 1>(what)
test t {{ let seen = eval entry(what: [Share(id: "a")]) }}
"#
    );
    let found = failures(&[("m.hgl", &text)]);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(
        found[0].starts_with("admission.graph_unmade SVC-11 `worth<N + 1>(what)`"),
        "{found:?}"
    );
}

/// ERR-8, SVC-11: a client in restart needs the parent's bind exactly once.
#[test]
fn restart_clients_need_a_bind() {
    for body in [
        "audit(x)\n    return capture{restart: true}(price, x).value",
        "return capture{restart: {\n        audit(x)\n        true\n    }}(price, x).value",
    ] {
        let check = |bind: &str| {
            let text = format!(
                r#"module m
publish audit(event: i64)
feed seen() -> i64
fn total(events: dict<requestor_id, i64>) -> i64 {{ when modified(events) {{ return 1 }} }}
adaptor journal serves audit, seen {{ seen = total(audit.event) }}
fn price(x: i64) -> i64 {{ when {{ return 100 // x }} }}
fn entry(x: i64) -> i64 {{
    {body}
}}
test t {{
{bind}    assert eval entry(x: [2]) == [50]
}}
"#
            );
            reported(&[("m.hgl", &text)], |program, diagnostics| {
                crate::admit(program, LIMITS, diagnostics);
            })
        };
        let failed = check("");
        assert!(
            matches!(&failed[..], [one] if one.starts_with("admission.not_bound SVC-11 `audit(x)`")),
            "{failed:?}"
        );
        assert_eq!(check("    bind journal\n"), Vec::<String>::new());
    }
}

/// TST-5, SVC-11, CTRL-1: an entry callback can select an ordinary arm.
#[test]
fn an_eval_entry_only_requires_the_selected_service() {
    let text = r#"module m
const LIVE: bool = true
feed quotes() -> i64
adaptor prices serves quotes { quotes = 7 }
fn apply(f: fn(i64) -> i64, x: i64) -> i64 => f(x)
test t {
    bind prices at "a"
    let seen = eval apply(fn(v) => if LIVE { quotes{path: "a"}() + v } else { quotes{path: "b"}() + v }, [1])
}
"#;
    let failed = failures(&[("m.hgl", text)]);
    assert!(failed.is_empty(), "{failed:#?}");
    let other = text.replace("= true", "= false");
    assert_eq!(failures(&[("m.hgl", &other)]).len(), 1);
}
