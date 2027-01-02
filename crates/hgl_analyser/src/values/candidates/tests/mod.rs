//! Tests for candidate argument reads, selection lookup and rollback.

use super::*;
use crate::values::read_results::{Results, ResultsMark};
use hgl_diagnostics::Diagnostics;
use hgl_source::{SourceMap, Span};

/// EXPR-5, EXPR-10: the option is not the operand, and a
/// configured operator does not introduce a signed literal.
#[test]
fn configured_unary_is_not_a_written_integer() {
    for (expr, expected) in [("-{k: 1} x", false), ("-{k: x} 1", false), ("-1", true)] {
        let tree = crate::tests::store(&format!("module m\nconst fn f(x: i64) -> i64 => {expr}\n"));
        let owner = crate::body::OwnerId(0);
        let body = tree.owner(owner);
        let root = SourceUse {
            owner,
            used: body.root(crate::body::Slot::Body).unwrap(),
            store: tree,
        };
        assert_eq!(
            is_integer_written(&root.tail().unwrap()),
            expected,
            "{expr}"
        );
    }
}

fn pending_call(at: Location) -> Selecting {
    Selecting {
        at,
        name: at,
        operator: OperatorRef {
            module: 0,
            declaration: 0,
        },
        operator_generics: Vec::new(),
        operator_type_packs: Vec::new(),
        said: None,
        form: crate::hir::Form::Named,
        arguments: Vec::new(),
        place: None,
        result_sets: Vec::new(),
        explicit_result: false,
        lifted: None,
        graph: false,
        scope: None,
        result: Some(Type::Scalar(Scalar::I64)),
        result_read: None,
        tag_test: None,
    }
}

/// GEN-7: doubling the prefix doubles the work of replaying one
/// nested call and a plain operand per selection (#2230).
#[test]
fn membership_lookup_visits_only_the_requested_records() {
    for count in [64, 128] {
        let mut sources = SourceMap::new();
        let file = sources.add("m.hgl", "x".repeat(256)).unwrap();
        let selecting = RefCell::new(Vec::new());
        let mut diagnostics = Diagnostics::new();
        let mut results = Results::new(&selecting, &mut diagnostics);
        for i in 0..count {
            let at = Location::new(file, Span::new(i, i + 1));
            results.record_selection(pending_call(at));
            assert!(results.trial_selection(at).is_some());
            assert!(
                results
                    .trial_selection(Location::new(file, Span::new(200, 201)))
                    .is_none()
            );
        }
        assert_eq!(results.trial_visits, count as usize + 1);
    }
}

/// GEN-7b: count record copies in the two assignment series of #2230.
/// Use small doublings of the same inputs and subtract Core's fixed work.
#[test]
fn repeated_membership_trials_copy_only_nested_calls() {
    measure_membership_trials([4, 8, 16]);
}

/// GEN-7b: run the full #2230 inputs explicitly in an optimized build.
#[test]
#[ignore = "large membership workloads, run with --release"]
fn full_membership_trial_counts() {
    measure_membership_trials([500, 1000, 2000]);
}

fn measure_membership_trials(counts: [usize; 3]) {
    use crate::values::read_results::TRIAL_RECORDS;
    let measure = |body: &str| {
        let (diagnostics, counts) = crate::tests::analyse_with_core(
            body,
            || TRIAL_RECORDS.set((0, 0)),
            || TRIAL_RECORDS.get(),
        );
        assert!(!diagnostics.has_errors(), "{diagnostics:?}");
        counts
    };
    let base = measure("");
    for width in [1, 21] {
        let operand = vec!["x"; width].join(" + ");
        let mut previous = None;
        for count in counts {
            let assignments = format!("    x = pick({operand}, t)\n").repeat(count);
            let (lookups, copies) = measure(&format!(
                "operator pick<B>(a: i64, b: B) -> i64\n\
                 impl const fn pick(a: i64, b: i64) -> i64 => a + b\n\
                 impl const fn pick(a: i64, b: str) -> i64 => a\n\
                 const fn w<T>(t: T) -> i64 requires T in {{i64, str}} {{\n\
                     var x: i64 = 0\n{assignments}    return x\n}}\n"
            ));
            let work = (lookups - base.0, copies - base.1);
            eprintln!(
                "{count} calls, {width} terms: {} lookups, {} copies",
                work.0, work.1
            );
            assert!(work.0 >= 2 * count);
            assert_eq!(work.1, 0, "{count} calls with {width} terms");
            if let Some(reads) = previous {
                assert_eq!(work.0, 2 * reads);
            }
            previous = Some(work.0);
        }
    }
}

// ERR-12 and GEN-7: a probe may reread a result selected before its mark.
#[test]
fn selection_result_read_overwrites_are_rolled_back_in_order() {
    let mut sources = SourceMap::new();
    let file = sources.add("m.hgl", "check(v)").unwrap();
    let at = Location::new(file, Span::new(0, 8));
    let selection = pending_call(at);
    let read = |scalar| InstanceResultRead {
        expected: Some((
            Type::Nullable(Box::new(Type::Scalar(scalar))),
            "argument".into(),
        )),
        scope: hir::ConfigurationRead {
            raise: hir::Raise::Execution,
            result: None,
            anonymous: false,
        },
    };
    let selecting = RefCell::new(vec![selection.clone()]);
    let mut diagnostics = Diagnostics::new();
    let mut results = Results::new(&selecting, &mut diagnostics);
    let outer = results.mark();
    assert_eq!(results.trial_selection(at).as_ref(), Some(&selection));
    let other = Location::new(file, Span::new(6, 7));
    let original = read(Scalar::I64);
    results.record_result_read(0, original.clone());

    type Rollback = fn(&mut Results<'_>, &ResultsMark);
    let rollbacks: [(&str, Rollback); 3] = [
        ("full", |results, probe| assert!(results.take_back(probe))),
        ("cold", |results, probe| results.discard_selections(probe)),
        ("size", |results, probe| results.discard_size_read(probe)),
    ];
    for (kind, rollback) in rollbacks {
        let probe = results.mark();
        results.record_result_read(0, read(Scalar::Str));
        results.record_result_read(0, read(Scalar::Bool));
        results.record_selection(selection.clone());
        results.record_result_read(1, read(Scalar::Str));
        results.record_selection(Selecting {
            at: other,
            ..selection.clone()
        });
        assert!(results.trial_selection(other).is_some());
        assert_eq!(
            results.trial_selection(at).unwrap().result_read,
            Some(read(Scalar::Bool))
        );
        results.record_selection_scope(0, &[]);

        rollback(&mut results, &probe);

        assert!(results.trial_selection(other).is_none());
        assert_eq!(
            results.trial_selection(at).unwrap().result_read.as_ref(),
            Some(&original)
        );
        let selections = results.selections();
        assert_eq!(selections.len(), 1, "{kind}");
        assert_eq!(
            selections[0].result_read.as_ref(),
            Some(&original),
            "{kind}"
        );
        assert!(selections[0].scope.is_none(), "{kind}");
    }

    assert!(results.take_back(&outer));
    assert_eq!(&*results.selections(), &[selection]);
}

/// Rule 3 (#1647): quantified option collection follows resolved
/// parameter bindings, so an enum member `.flag` never collects an
/// unreferenced `flag` parameter when another parameter is referenced.
#[test]
fn condition_option_names_ignores_member_tokens_spelled_like_parameters() {
    let mut sources = SourceMap::new();
    let mut diagnostics = Diagnostics::new();
    let file = sources
        .add(
            "m.hgl",
            concat!(
                "module m\n",
                "enum Mode { flag, fast }\n",
                "operator pick<...Ts>(const chosen: Mode = .fast, const flag: Mode = .fast, xs: ...Ts) -> i64\n",
                "impl const fn pick<...Ts>(const chosen: Mode = .fast, const flag: Mode = .fast, xs: ...Ts) -> i64\n",
                "    requires /* c */ chosen /* c */ == .flag && each E in /* c */ types(/* c */ Ts /* c */) { E == i64 }\n",
                "    => 1\n",
            ),
        )
        .unwrap();
    let program = crate::tests::analyse_files(&sources, &[file], &mut diagnostics);
    // GEN-3: the ordinary parameter rejects where the `requires`
    // names it. It still tells which candidate a call is for.
    assert_eq!(diagnostics.len(), 1, "{diagnostics:?}");
    let module = program.module("m").unwrap();
    let index = module
        .declarations
        .iter()
        .position(|declaration| declaration.requirement(&program).is_some())
        .unwrap();
    let candidate = &module.declarations[index];
    let crate::types::Detail::Callable(signature) = &module.details[index] else {
        panic!("candidate has a callable signature");
    };
    let condition = candidate.requirement(&program).unwrap();
    let collected = super::condition_option_names(&program, &condition, &signature.parameters);
    assert_eq!(collected, ["chosen"]);
}

// Each analysis runs on its own thread, so concurrent tests count only their work.
thread_local! {
    /// GEN-17: unread pack entries marked while resolving member sets.
    pub(super) static PACK_MARKERS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    /// GEN-5g: expressions inspected for sequences that take a type from the call.
    pub(super) static SEQUENCE_VISITS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

fn selection_work(body: &str) -> (usize, usize) {
    let (diagnostics, work) = crate::tests::analyse_with_core(
        body,
        || {
            PACK_MARKERS.set(0);
            SEQUENCE_VISITS.set(0);
        },
        || (PACK_MARKERS.get(), SEQUENCE_VISITS.get()),
    );
    assert!(diagnostics.as_slice().is_empty(), "{body}\n{diagnostics:?}");
    work
}

/// OPS-1, GEN-5g: inspect the operands of each addition without descending
/// through the sum to its left. Subtract the fixed cost of checking Core.
#[test]
fn long_scalar_sum() {
    let base = selection_work("").1;
    for count in [100, 200] {
        let sum = vec!["x"; count].join(" + ");
        let visits = selection_work(&format!("const fn total(x: i64) -> i64 => {sum}")).1 - base;
        // Allow a second pass over the two operands of each link.
        assert!(
            visits > 0 && visits <= 4 * (count - 1),
            "{count} terms, {visits} visits"
        );
    }
}

/// GEN-17: give every named input the same literal and vary the set
/// that can give it a reading. Return the number of marker writes.
fn wide_pack(count: usize, constants: &str, alternatives: &[String], reverse: bool) -> usize {
    let parameters = (0..count).map(|i| format!("p{i}: i64")).collect::<Vec<_>>();
    let mut arguments = (0..count).map(|i| format!("p{i}: [3]")).collect::<Vec<_>>();
    if reverse {
        arguments.reverse();
    }
    let mut choices = vec!["list<i64>".to_string()];
    choices.extend_from_slice(alternatives);
    selection_work(&format!(
        "{constants}fn wide({}) -> i64 => p0
operator chain<R, ...Ps, ...As>(f: fn(...{{Ps}}) -> R, args: ...{{As for f}}) -> i64
impl fn chain<R, ...Ps, ...As>(f: fn(...{{Ps}}) -> R, args: ...{{As for f}}) -> i64
    requires each k in arg_keys(As) {{ As[k] in {{{}}} }} => 1
fn call() -> i64 => chain(wide, {})",
        parameters.join(", "),
        choices.join(", "),
        arguments.join(", ")
    ))
    .0
}

/// GEN-17: one round marks every independent singleton exactly once.
#[test]
fn wide_singleton_pack() {
    let base = selection_work("").0;
    for count in [64, 128] {
        assert_eq!(wide_pack(count, "", &[], false) - base, count);
    }
}

/// EXPR-9, GEN-17: a list cannot be a dictionary. A list of sibling
/// types can require waiting, but each literal still has one reading.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn literals_waiting_on_siblings_are_read_once_each() {
    let shapes: [fn(usize) -> String; 2] = [
        |index| format!("dict<str, As[k{index}]>"),
        |index| format!("list<As[k{index}]>"),
    ];
    for shape in shapes {
        for count in [6, 9, 10] {
            let constants: String = (0..count)
                .map(|i| format!("const k{i}: str = \"p{i}\"\n"))
                .collect();
            let alternatives: Vec<_> = (0..count).map(shape).collect();
            for reverse in [false, true] {
                wide_pack(count, &constants, &alternatives, reverse);
            }
        }
    }
}
