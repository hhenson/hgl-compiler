//! Tests that the work of lowering grows as its input does (#3449). Each
//! counts one unit of [`Work`] over a program of one size and over one twice
//! as large. The larger may do at most twice as much: work that compares each
//! part with each other part does four times.

use hgl_analyser::hir::{ExprKind, walk_statements};
use hgl_analyser::{Scalar, Type};
use hgl_diagnostics::Diagnostics;

use super::support::services::{LIMITS, UNMADE, failures};
use super::{PASSES, on_sized_stack, program};
use crate::reasons;
use crate::runs::{Given, RunPlan, wired};
use crate::selection::{Site, Step};
use crate::wire::{Input, Operand, Wire, Wired, readers::Collector};
use crate::work::{Work, counted};

/// `line` for each of `0..count`, joined with `between`.
fn each(count: usize, between: &str, line: impl Fn(usize) -> String) -> String {
    let lines: Vec<String> = (0..count).map(line).collect();
    lines.join(between)
}

/// The units of `work` that lowering `source` takes. It must lower with no
/// report.
#[track_caller]
fn lowering(work: Work, source: &str) -> usize {
    let program = program(&[("m.hgl", source)]);
    let mut diagnostics = Diagnostics::new();
    let (_, units) = counted(work, || {
        crate::lower(&program, LIMITS, PASSES, &mut diagnostics)
    });
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    units
}

/// Holds `work` over the program of 64 parts to twice that over 32, and each
/// to at least one unit for each part where it is `met` at all.
#[track_caller]
fn linear(work: Work, met: bool, source: impl Fn(usize) -> String) {
    let [once, twice] = [32, 64].map(|parts| lowering(work, &source(parts)));
    assert!(!met || once >= 32, "{work:?}: {once} for 32 parts");
    assert!(twice <= 2 * once, "{work:?}: {once} and then {twice}");
}

/// SVC-3, SVC-3b, SVC-11 item 10: distinct paths of a plain feed need
/// no argument comparisons and one display name each, even on repeated use.
#[test]
fn many_paths_of_one_feed_are_named_once() {
    let paths = 200;
    let binds = each(paths, "\n", |i| format!("    bind source at \"p{i}\""));
    let source = format!(
        "module m\nfeed price() -> i64\nadaptor source serves price {{ price = 1 }}\n{}",
        quiet(&binds)
    );
    let program = program(&[("m.hgl", &source)]);
    let mut diagnostics = Diagnostics::new();
    let (comparisons, names) = counted(Work::InstanceName, || {
        let (lowered, comparisons) = counted(Work::InstanceComparison, || {
            crate::lower(&program, LIMITS, PASSES, &mut diagnostics)
        });
        let services = &lowered.services;
        assert!(diagnostics.is_empty(), "{diagnostics:?}");
        assert_eq!(services.instances().len(), paths);
        for (number, instance) in services.instances().iter().enumerate().rev() {
            let path = instance.path.as_ref().unwrap();
            for _ in 0..2 {
                assert_eq!(
                    services.name(&program, number),
                    format!("m::price at {path:?}")
                );
            }
        }
        comparisons
    });
    assert_eq!(comparisons, 0);
    assert_eq!(names, paths);
}

/// CEVAL-1: each trace of an eval is matched with the input it is replayed to
/// in one pass over both.
#[test]
fn the_replays_of_an_eval_are_found_in_one_pass() {
    linear(Work::ReplayPosition, true, |traces| {
        let inputs = each(traces, ", ", |index| format!("x{index}: i64"));
        let given = each(traces, ", ", |_| "[1]".to_string());
        format!(
            "module m\nfn f({inputs}) -> i64 => x0\ntest t {{ assert eval f({given}) == [1] }}\n"
        )
    });
}

/// Each input of the call of `plan`, a held one or a lifted one, by the
/// parameter it is for and the place of what it takes among `plan.given`.
fn inputs(plan: &RunPlan) -> Vec<(usize, usize)> {
    let run = plan.call.as_ref().expect("a call");
    let Some(Step::Wire(Wire { what, .. })) = run.steps.last() else {
        panic!("the call last: {run:?}")
    };
    let inputs: &[Input] = match what {
        Wired::Call { call } => &call.inputs,
        Wired::Lifted { lifted } => &lifted.call.inputs,
        other => panic!("a call: {other:?}"),
    };
    let taken = inputs.iter().map(|input| match input.from {
        Ok(Operand::Input { index }) => (input.parameter, index),
        _ => panic!("an input of the run: {input:?}"),
    });
    taken.collect()
}

/// EXPR-2, CEVAL-1, TST-5: traces written by name out of the order declared,
/// with a held constant between them, are replayed as written, and each
/// parameter takes its own. A trace that no input is wired for is refused.
#[test]
fn replays_follow_the_arguments_written() {
    let source = "module m
const divisor: i64 = 2
fn wired(a: i64, b: bool, const k: i64) -> i64 {
    when valid(a) && valid(b) { return a * k }
}
const fn plain(a: i64, b: bool, k: i64) -> i64 => a * k
test t {
    assert eval wired(b: [true], k: 6 // divisor, a: [7 // divisor]) == [9]
    assert eval plain(b: [true], a: [1], k: [2]) == [2]
}
";
    let program = program(&[("m.hgl", source)]);
    let mut diagnostics = Diagnostics::new();
    let lowered = crate::lower(&program, LIMITS, PASSES, &mut diagnostics);
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    let plans: Vec<&RunPlan> = lowered
        .runs
        .tests()
        .flat_map(|(_, plans)| plans)
        .map(|(_, plan)| plan.as_ref().expect("a plan"))
        .collect();
    let given: Vec<Vec<Option<Type>>> = plans
        .iter()
        .map(|plan| {
            plan.given
                .iter()
                .map(|given| match given {
                    Given::Replayed(replayed) => Some(replayed.ty.clone()),
                    Given::Held { .. } => None,
                })
                .collect()
        })
        .collect();
    let [bool, int] = [Scalar::Bool, Scalar::I64].map(|scalar| Some(Type::Scalar(scalar)));
    assert_eq!(
        given,
        [
            vec![bool.clone(), None, int.clone()],
            vec![bool, int.clone(), int]
        ]
    );
    // `a`, `b` and `k` in turn, each with where it is written.
    assert_eq!(inputs(plans[0]), [(0, 2), (1, 0), (2, 1)]);
    assert_eq!(inputs(plans[1]), [(0, 1), (1, 0), (2, 2)]);

    let module = program.module_index("m").expect("module m");
    let body = program.modules[module].test_bodies[0]
        .as_ref()
        .expect("the test");
    let instances = super::typed(&program, LIMITS);
    let site = Site {
        program: &program,
        instances: &instances,
        locals: &body.locals,
        statements: &body.statements,
        hoisted: &[],
        bound: &[],
        is_connection: &|_| false,
        readers: &Collector::default(),
        unrolled: false,
        result: None,
        passes: PASSES,
    };
    let mut refused = 0;
    walk_statements(&body.statements, &mut |value| {
        let ExprKind::Eval { call, .. } = &value.kind else {
            return;
        };
        let ExprKind::Call { arguments, .. } = &call.kind else {
            panic!("a call")
        };
        // Without the input of `a`, after the first trace and the constant.
        let mut wiring = crate::instances::run_wiring(&program, call, &value.ty).expect("a wiring");
        let gone = wiring.inputs.remove(1).0;
        let error = wired(&site, value, wiring).expect_err("a trace with no input");
        assert_eq!(error.reason.name, reasons::RULED_OUT.name);
        assert_eq!(error.at, arguments[gone].value.at);
        refused += 1;
    });
    assert_eq!(refused, 2);
}

/// UNIT-8, EXPR-2: each default that a run holds is read once for the
/// parameter it is of.
#[test]
fn held_defaults_are_found_by_their_parameters() {
    linear(Work::DefaultSlot, true, |defaults| {
        let left = each(defaults, "", |index| {
            format!(", const k{index}: i64 = 1 + 1")
        });
        format!(
            "application m
const divisor: i64 = 2
fn ticks(const values: list<i64>) -> i64 {{
    for value in values {{ yield 1s: value }}
}}
fn counted(const upto: i64{left}) -> i64 {{ return ticks([upto, upto * k0]) }}
eval counted(upto: 6 // divisor)
"
        )
    });
}

/// FN-14: what an anonymous function captures is bound once, however many
/// other captures it has.
#[test]
fn captures_are_bound_in_one_pass() {
    linear(Work::CaptureSlot, true, |captures| {
        let inputs = each(captures, ", ", |index| format!("x{index}: i64"));
        let read = each(captures, ", ", |index| format!("x{index}"));
        format!(
            "module m
fn node(m: i64, {inputs}) -> i64 {{ when {{ return m }} }}
fn mapped(items: list<i64>, {inputs}) -> list<i64> =>
    map(fn(m: i64) => node(m, {read}), items)
"
        )
    });
}

/// CTRL-7: the children of one selection share what they start with.
#[test]
fn the_cases_of_a_switch_share_their_inputs() {
    linear(Work::BoundInput, true, |cases| {
        let inputs = each(cases, ", ", |index| format!("x{index}: i64"));
        let arms = each(cases - 1, "\n", |index| {
            format!("        case {index}: return x{index}")
        });
        let last = cases - 1;
        format!(
            "module m
fn pick(route: i64, {inputs}) -> i64 {{
    switch route {{
{arms}
        default: return x{last}
    }}
}}
"
        )
    });
}

/// CTRL-7, FN-3: so do those whose own work can fail in wiring.
#[test]
fn the_cases_that_can_fail_share_their_inputs() {
    linear(Work::BoundInput, true, |cases| {
        let inputs = each(cases, ", ", |index| format!("x{index}: i64"));
        let arms = each(cases - 1, "\n", |index| {
            format!("        case {index}: return held(x{index}, 6 // k)")
        });
        let last = cases - 1;
        format!(
            "module m
fn held(x: i64, const by: i64) -> i64 {{ when {{ return x + by }} }}
fn pick(route: i64, const k: i64, {inputs}) -> i64 {{
    switch route {{
{arms}
        default: return held(x{last}, 6 // k)
    }}
}}
"
        )
    });
}

/// UNIT-12: the locals that the cases of an ordinary `switch` bind are looked
/// for together.
#[test]
fn the_locals_of_a_case_are_looked_for_together() {
    let source = |locals: usize, selector: &str| {
        let lets = each(locals, "\n", |index| {
            format!("            let v{index} = x + {index}")
        });
        let last = locals - 1;
        format!(
            "module m
fn cased(x: i64, const flag: bool) -> i64 {{
    switch {selector} {{
        case true:
{lets}
            return v{last}
        default: return x
    }}
}}
"
        )
    };
    for selector in ["flag", "false"] {
        let [once, twice] =
            [32, 64].map(|locals| lowering(Work::MentionedDeclaration, &source(locals, selector)));
        assert!(twice <= 2 * once, "{selector}: {once} and then {twice}");
    }
}

/// FN-3, ERR-15: a result given as its nullable is read before the node, so
/// its calls make no variants to compare.
#[test]
fn nullable_reads_make_no_input_variants() {
    let calls = each(32, "\n", |index| {
        format!("fn consume{index}(r: result<i64, error>) -> i64 => consumer(r)")
    });
    let source =
        format!("module m\nfn consumer(n: i64?) -> i64 {{ when {{ return 1 }} }}\n{calls}\n");
    assert_eq!(lowering(Work::VariantCompared, &source), 0);
}

/// A test that binds `binds` and evaluates a graph that calls no service.
fn quiet(binds: &str) -> String {
    format!(
        "fn one() -> i64 {{ when {{ return 1 }} }}\ntest t {{\n{binds}\n    assert eval one() == [1]\n}}\n"
    )
}

/// SVC-39: an output that nothing reaches is no end of a step, so neither what
/// serves it nor where it is assigned is looked for. No step has no vertex.
#[test]
fn constant_feeds_make_no_step() {
    for feeds in [32, 64] {
        let declared = each(feeds, "\n", |index| format!("feed f{index}() -> i64"));
        let served = each(feeds, ", ", |index| format!("f{index}"));
        let assigned = each(feeds, "\n", |index| format!("    f{index} = 1"));
        let source = format!(
            "module m\n{declared}\nadaptor all serves {served} {{\n{assigned}\n}}\n{}",
            quiet("    bind all")
        );
        for work in [Work::Endpoint, Work::CycleVertex] {
            assert_eq!(lowering(work, &source), 0, "{work:?} of {feeds}");
        }
    }
}

/// SVC-39: a run with no step has no vertex, however many instances the other
/// runs of the program have.
#[test]
fn an_instance_of_another_run_is_no_vertex() {
    let tests = each(32, "\n", |index| {
        format!("test t{index} {{\n    bind held at \"p{index}\"\n    assert eval one() == [1]\n}}")
    });
    let source = format!(
        "module m
feed f() -> i64
adaptor held serves f {{ f = 1 }}
fn one() -> i64 {{ when {{ return 1 }} }}
{tests}
"
    );
    assert_eq!(lowering(Work::CycleVertex, &source), 0);
}

/// SVC-38, SVC-49: what an adaptor assigns is read once for all it serves.
#[test]
fn assignments_are_read_in_one_pass() {
    linear(Work::AssignmentRead, true, |channels| {
        let declared = each(channels, "\n", |index| format!("channel c{index}() -> i64"));
        let served = each(channels, ", ", |index| format!("c{index}"));
        let assigned = each(channels, "\n", |index| format!("    c{index} = {index}"));
        format!(
            "module m\n{declared}\nadaptor all serves {served} {{\n{assigned}\n}}\n{}",
            quiet("    bind all")
        )
    });
}

/// SVC-39: two calls of services are compared only where they stand at one
/// place.
#[test]
fn calls_at_other_places_are_not_compared() {
    let source = |calls: usize| {
        let lets = each(calls, "\n", |index| format!("    let v{index} = a()"));
        let sum = each(calls, " + ", |index| format!("v{index}"));
        format!(
            "module m
feed a() -> i64
adaptor held serves a {{ a = 1 }}
fn client() -> i64 {{
{lets}
    return {sum}
}}
test t {{
    bind held
    assert eval client() == [{calls}]
}}
"
        )
    };
    // The count is kept for each thread, so `linear` runs whole on this one.
    on_sized_stack(|| linear(Work::CallCompared, false, source));
}

/// SVC-11 item 7: each client that an eval reaches is looked for once, and so
/// is each report, which is made once however many evals fail alike.
#[test]
fn unbound_feeds_are_said_once() {
    for feeds in [8, 16] {
        let declared = each(feeds, "\n", |index| format!("feed f{index}() -> i64"));
        let sum = each(feeds, " + ", |index| format!("f{index}()"));
        let evals = each(feeds, "\n", |index| {
            format!("    let v{index} = eval client()")
        });
        let source = format!(
            "module m\n{declared}\nfn client() -> i64 => {sum} + f0()\ntest t {{\n{evals}\n}}\n"
        );
        let files = [("m.hgl", source.as_str())];
        let (failed, reports) = counted(Work::ReportLookup, || failures(&files));
        assert_eq!(reports, feeds * feeds);
        assert_eq!(failed.len(), feeds, "{failed:#?}");
        for (index, report) in failed.iter().enumerate() {
            let start = format!("admission.not_bound SVC-11 `f{index}()`");
            assert!(report.starts_with(&start), "{report}");
        }
        // The first feed is called twice.
        let (_, clients) = counted(Work::ReachedLookup, || failures(&files));
        assert_eq!(clients, feeds * (feeds + 1));
    }
}

/// The failures of [`UNMADE`], with `declared` after it, for a run of `entry`
/// under `bind fix`, and the units of `work` they take.
fn searched(work: Work, declared: &str, entry: &str) -> (Vec<String>, usize) {
    let source = format!(
        "{UNMADE}{declared}\nfn entry(s: str) -> f64 {{\n{entry}\n}}\n\
         test t {{\n    bind fix\n    let seen = eval entry([\"x\"])\n}}\n"
    );
    counted(work, || failures(&[("m.hgl", &source)]))
}

/// Holds `failed` to the one report that `at` has no instance.
#[track_caller]
fn unmade_at(failed: &[String], at: &str) {
    let start = format!("admission.graph_unmade SVC-11 `{at}`");
    assert!(
        matches!(failed, [one] if one.starts_with(&start)),
        "{failed:#?}"
    );
}

/// UNIT-13: the pass is asked once for the instance of a call, which it gives
/// or says why there is none, though both the call and what it is given are
/// read for it.
#[test]
fn the_instance_of_a_call_is_asked_for_once() {
    let asked = |entry: &str| searched(Work::Resolved, "", entry);
    let (none, before) = asked("    return quotes(s)");
    assert!(none.is_empty(), "{none:#?}");
    let (made, after) = asked("    return plain<2>(s)");
    assert!(made.is_empty(), "{made:#?}");
    assert_eq!(after, before + 1);
    let (passed, after) = asked("    return often<N + 1>(quotes, s)");
    assert!(passed.is_empty(), "{passed:#?}");
    assert_eq!(after, before + 1);
    // No call of a node that is given says what instance it is of.
    let node = "fn noded<T>(s: T) -> f64 { when valid(s) { return 1.0 } }";
    let (passed, after) = searched(
        Work::Resolved,
        node,
        "    return often<N + 1>(noded<str>, s)",
    );
    assert!(passed.is_empty(), "{passed:#?}");
    assert_eq!(after, before + 1);
    let (failed, _) = asked("    return often<N + 1>(times<2>, s)");
    unmade_at(&failed, "often<N + 1>(times<2>, s)");
}

/// SVC-11 item 7: a declaration is searched for a call of a service once,
/// however many calls of it have no instance.
#[test]
fn a_declaration_is_searched_once() {
    let calls = |calls: usize, tail: &str| {
        let lets = each(calls, "\n", |index| format!("    let a{index} = {index}.0"));
        let wide =
            format!("fn wide<const K: i64>(s: str) -> f64 {{\n{lets}\n    return {tail}\n}}");
        let entry = each(calls, "\n", |index| {
            format!("    let v{index} = wide<N + 1>(s)")
        });
        searched(
            Work::SearchedStatement,
            &wide,
            &format!("{entry}\n    return v0"),
        )
    };
    let ((none, once), (_, twice)) = (calls(32, "1.0 * K"), calls(64, "1.0 * K"));
    assert!(none.is_empty(), "{none:#?}");
    assert!(once >= 32 && twice <= 2 * once, "{once} and then {twice}");
    // Each call of one that may call a service is a report of its own.
    let (failed, _) = calls(8, "quotes(s) * K");
    assert_eq!(failed.len(), 8, "{failed:#?}");
}

/// GEN-7: the candidates of an operator are looked for once in a search.
#[test]
fn the_candidates_of_an_operator_are_found_once() {
    let scans = |negations: usize| {
        let lets = each(negations, "\n", |index| {
            format!("    let less{index} = -opened(value)")
        });
        let declared = format!(
            "fn less<T, const K: i64>(value: T) -> f64 requires opened(T) {{\n{lets}\n    1.0 * K\n}}"
        );
        let (failed, scans) = searched(
            Work::OperatorScan,
            &declared,
            "    return less<i64, N + 1>(1)",
        );
        unmade_at(&failed, "less<i64, N + 1>(1)");
        scans
    };
    assert_eq!(scans(32), scans(64));
}

/// SVC-11 item 7: the first call of a service ends the search, and every call
/// before it is looked at.
#[test]
fn a_service_found_ends_the_search() {
    let read = |entries: String| {
        let declared = format!(
            "fn listed<const K: i64>(s: str) -> f64 {{\n    let both = [{entries}]\n    \
             return both[0] * K\n}}"
        );
        let entry = "    return listed<N + 1>(s)";
        let (failed, calls) = searched(Work::SearchedCall, &declared, entry);
        unmade_at(&failed, "listed<N + 1>(s)");
        calls
    };
    let first = |count: usize| read(each(count, ", ", |_| "quotes(s)".to_string()));
    assert_eq!(first(32), first(64));
    let last = |count: usize| {
        let others = each(count - 1, ", ", |_| "plain<K>(s)".to_string());
        read(format!("{others}, quotes(s)"))
    };
    assert_eq!(last(32), first(32) + 31);
    assert_eq!(last(64), first(64) + 63);
}

/// UNIT-11: core is looked for once in a search, however many graphs it reads.
#[test]
fn core_is_found_once_in_a_search() {
    let failed = |count: usize, leaf: &str| {
        let graphs = each(count - 1, "\n", |index| {
            let next = index + 1;
            format!("fn g{index}<const K: i64>(s: str) -> f64 => g{next}<K>(s)")
        });
        let last = count - 1;
        let source = format!(
            "module m
native const fn unknown_i64() -> i64
const N: i64 = unknown_i64()
subscribe quotes(symbol: str) -> f64
fn all(keys: set<str>) -> dict<str, f64> {{ when {{ }} }}
adaptor fix serves quotes {{ quotes = all(quotes.keys) }}
{graphs}
fn g{last}<const K: i64>(s: str) -> f64 => {leaf} * K
fn entry(s: str) -> f64 => g0<N + 1>(s)
test t {{
    bind fix
    let seen = eval entry([\"x\"])
}}
"
        );
        let others: Vec<(String, String)> = (0..count)
            .map(|index| {
                let name = format!("a{index:02}");
                (
                    format!("{name}.hgl"),
                    format!("module {name}\nconst A: i64 = 1\n"),
                )
            })
            .collect();
        let mut files: Vec<(&str, &str)> = others
            .iter()
            .map(|(path, text)| (path.as_str(), text.as_str()))
            .collect();
        files.push(("m.hgl", &source));
        counted(Work::CoreLookup, || failures(&files))
    };
    for count in [32, 64] {
        // The modules before core, and core.
        let (none, looked) = failed(count, "1.0");
        assert!(none.is_empty(), "{none:#?}");
        assert!((1..=count + 1).contains(&looked), "{looked} for {count}");
        let (refused, _) = failed(count, "quotes(s)");
        unmade_at(&refused, "g0<N + 1>(s)");
    }
}

/// UNIT-12, FN-14: each switch compares its uses with one body count.
#[test]
fn sequential_switches_share_the_body_mention_count() {
    linear(Work::MentionedDeclaration, true, |count| {
        let switches = each(count, "\n", |index| {
            format!("    switch x {{ default: let v{index} = x }}")
        });
        let last = count - 1;
        format!("module m\nconst fn pick(x: i64) -> i64 {{\n{switches}\n    return v{last}\n}}\n")
    });
}
