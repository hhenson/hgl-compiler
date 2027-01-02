//! Generic instances in the analyser, from calls and standalone requests.
//! Each test cites its rule.

use crate::common;

use common::{Checked, body, module};
use hgl_analyser::hir::{
    Answer, Body, Callee, Expr, ExprKind, Raise, TypePackArgument, Value, walk_statements,
};
use hgl_analyser::limits::{Limit, Limits};
use hgl_analyser::{
    Argument, CallableLimit, CallableLimits, Constant, ConstantValue, Detail, EndpointShapes,
    Scalar, Signature, Type,
};
use hgl_diagnostics::{Code, Diagnostics, Location};

/// No lines.
const NONE: [&str; 0] = [];

/// The declaration `name` of the module `m`.
fn position_of(checked: &Checked, name: &str) -> (usize, usize) {
    let modules = &checked.program.modules;
    let own = modules.iter().position(|one| one.path == "m").unwrap();
    let mut declarations = modules[own].declarations.iter();
    (own, declarations.position(|one| one.name == name).unwrap())
}

/// How many instances of `declaration` the pass makes for a target.
fn made(checked: &Checked, declaration: (usize, usize)) -> usize {
    let mut diagnostics = Default::default();
    let made = common::monomorphise_with_diagnostics(&checked.program, &mut diagnostics);
    let all = made.instances().iter();
    all.filter(|one| one.key.declaration == declaration).count()
}

/// GEN-13: how many instances of a declaration are made from one call is a
/// limit that the program has. `more` makes none of `same` beside the one it
/// reaches, which `go` made.
#[test]
fn a_program_limits_the_instances_made_from_one_call() {
    let mut checked = module(
        "const fn same<T>(x: T) -> T => x\n\
         const fn second<T>(x: i64, y: T) -> i64 => x\n\
         const fn both<T>(x: T) -> i64 => second(same(1), same(x))\n\
         const fn go() -> i64 => same(1)\n\
         const fn more() -> i64 => both(\"s\")\n",
    );
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    let same = position_of(&checked, "same");
    assert_eq!(made(&checked, same), 2);
    checked.program.limits = Limits::DEFAULT.with(Limit::Instances, 1);
    assert_eq!(made(&checked, same), 1);
}

/// The lines of `source`, from zero, with the calls that a target rejects where
/// one call may reach one instance of a declaration.
fn rejected_calls(source: &str) -> Vec<usize> {
    let helpers = "const fn same<T>(x: T) -> T => x\n\
         const fn second<T>(x: i64, y: T) -> i64 => x\n\
         const fn keep(x: i64, y: i64) -> i64 => x\n\
         const fn both<T>(x: T) -> i64 => second(same(1), same(x))\n\
         const fn inner<T>(x: T) -> i64 => second(0, same(x))\n\
         const fn outer<T>(x: T) -> i64 => keep(same(1), inner(x))\n\
         const fn deep<T>(x: T) -> i64 => inner(x)\n";
    let text = format!("{helpers}{source}");
    let mut checked = module(&text);
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    checked.program.limits = Limits::DEFAULT.with(Limit::Instances, 1);
    let mut diagnostics = Default::default();
    common::monomorphise_with_diagnostics(&checked.program, &mut diagnostics);
    let limit = Code::Catalogued(hgl_analyser::codes::INSTANCE_LIMIT);
    let reports = diagnostics.as_slice().iter();
    let limited = reports.filter(|report| report.code == limit);
    // `module` writes one line, `module m`, before the text.
    let before = "module m\n".len() + helpers.len();
    let line = |start: u32| source[..start as usize - before].matches('\n').count();
    limited
        .map(|report| line(report.primary.span.start))
        .collect()
}

/// GEN-13: the instances that other calls made count for each call that
/// reaches them, through an instance made already too.
#[test]
fn a_call_is_held_to_the_limit_by_the_instances_of_others() {
    let apart = "const fn number() -> i64 => same(1)\n\
                 const fn text() -> str => same(\"s\")\n";
    assert!(rejected_calls(apart).is_empty());
    // Both instances are there before `both` asks for them.
    let found = format!("{apart}const fn more() -> i64 => both(\"s\")\n");
    assert_eq!(rejected_calls(&found), [2]);
    // `outer` finds `inner<str>`, whose body calls `same<str>`.
    let through = "const fn text() -> i64 => inner(\"s\")\n\
                   const fn more() -> i64 => outer(\"s\")\n";
    assert_eq!(rejected_calls(through), [1]);
    // `both` is refused `same<str>` before `deep` makes it. That holds for each
    // call of `both`, though its body is followed for the first alone.
    let later = "const fn more() -> i64 => both(\"s\")\n\
                 const fn again() -> i64 => both(\"s\")\n\
                 const fn text() -> i64 => deep(\"s\")\n";
    assert_eq!(rejected_calls(later), [0, 1]);
}

/// FN-17: a request refused on a chain that grows is a call of the instance all
/// the same where a shorter chain makes it later. One that no chain makes stays
/// without an instance.
#[test]
fn a_call_refused_for_growth_reaches_the_instance_made_later() {
    // `turn(same, f)` asks for `turn(f, f)`, whose first function is deeper.
    // `last` asks for the same one with no `turn` above it, and a step later.
    let checked = module(
        "const fn same(x: i64) -> i64 => x\n\
         const fn keep(x: i64, y: i64) -> i64 => x\n\
         const fn turn(f: const fn(i64) -> i64, g: const fn(i64) -> i64, again: bool) -> i64 =>\n    \
             if again { turn(g, g, false) } else { f(1) }\n\
         const fn last(f: const fn(i64) -> i64) -> i64 => turn(f, f, false)\n\
         const fn late(f: const fn(i64) -> i64) -> i64 => last(f)\n\
         const fn split(f: const fn(i64) -> i64) -> i64 => keep(turn(same, f, true), late(f))\n\
         const fn made() -> i64 => split(fn(n) => n)\n\
         const fn alone() -> i64 => turn(same, fn(n) => n, true)\n",
    );
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    let limits = CallableLimits {
        size: 1_000,
        total: 10_000,
        depth: 100,
        growth: 0,
    };
    let mut diagnostics = Diagnostics::new();
    let pass = hgl_analyser::monomorphise(&checked.program, limits, &mut diagnostics);
    assert!(!diagnostics.has_errors(), "{diagnostics:?}");
    // The `turn(f, f)` of each `turn(same, f)` was refused, under `made` too.
    let declined: Vec<_> = pass.declined().into_iter().map(|(_, why)| why).collect();
    assert_eq!(declined, [CallableLimit::Growth; 2]);

    let all = pass.instances();
    let [turn, last, split] = ["turn", "last", "split"].map(|name| position_of(&checked, name));
    // The instances of `callee` among those that `edges` reach.
    let reached = |edges: &[(Location, usize)], callee: (usize, usize)| -> Vec<usize> {
        let indices = edges.iter().map(|&(_, index)| index);
        indices
            .filter(|&index| all[index].key.declaration == callee)
            .collect()
    };
    let [split] = reached(pass.roots(), split)[..] else {
        panic!("one call of `split`");
    };
    let [growing] = reached(&all[split].makes, turn)[..] else {
        panic!("one call of `turn` in `split`");
    };
    let last = all.iter().find(|one| one.key.declaration == last);
    let later = reached(&last.expect("`last` is made").makes, turn);
    assert_eq!(later.len(), 1);
    assert_ne!(later, [growing]);
    assert_eq!(reached(&all[growing].makes, turn), later);

    let [alone] = reached(pass.roots(), turn)[..] else {
        panic!("one call of `turn` outside every instance");
    };
    assert!(reached(&all[alone].makes, turn).is_empty());
    let turns = all.iter().filter(|one| one.key.declaration == turn);
    assert_eq!(turns.count(), 3);
}

/// TIME-9a.3, TYPE-12, GEN-13: what a struct's fields hold does not depend on
/// the limits of the program, as no instance is made to read it.
#[test]
fn a_limit_hides_no_field_of_a_struct() {
    let mut checked = module(
        "abstract struct Shape { id: i64 }\n\
         struct Holder<T> {\n    shape: Shape\n    item: T\n}\n\
         struct Recent<T> {\n    recent: rolling_window<i64, 2>\n    item: T\n}\n\
         struct Uses {\n    held: Holder<list<i64>>\n    seen: Recent<list<i64>>\n}\n",
    );
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    let (own, uses) = position_of(&checked, "Uses");
    let Detail::Struct(read) = &checked.program.modules[own].details[uses] else {
        panic!("a struct");
    };
    let [held, seen] = [0, 1].map(|index| read.members[index].ty.clone());
    for limit in [Limit::TypeNesting, Limit::ArgumentText, Limit::Instances] {
        checked.program.limits = Limits::DEFAULT.with(limit, 1);
        assert!(held.has_abstract_endpoint(&checked.program), "{limit:?}");
        assert!(seen.has_window_field(&checked.program), "{limit:?}");
    }
}

/// GEN-13: an instance that the analysis has read is not made for a target
/// either where its arguments are past a limit of the program.
#[test]
fn a_program_limits_the_arguments_of_the_instances_made() {
    let mut checked = module(
        "const fn same<T>(x: T) -> T => x\n\
         const fn go() -> list<i64> => same([1])\n",
    );
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    let same = position_of(&checked, "same");
    assert_eq!(made(&checked, same), 1);
    for limit in [Limit::TypeNesting, Limit::ArgumentText] {
        checked.program.limits = Limits::DEFAULT.with(limit, 1);
        assert_eq!(made(&checked, same), 0, "{limit:?}");
    }
}

/// TYPE-25.8: the parts of a key are dropped at a position that is no key's,
/// whatever weight the program sets: no check refuses the type for it yet.
#[test]
fn a_type_weight_does_not_keep_the_parts_of_a_key() {
    let mut checked = module("struct Row<...Ts> { cells: tuple<...Ts> }\n");
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    let row = position_of(&checked, "Row");
    let plain = Type::Scalar(Scalar::I64);
    for weight in [10_000, 0] {
        checked.program.limits = Limits::DEFAULT.with(Limit::TypeWeight, weight);
        let keyed = Type::Keyed(Box::new(plain.clone()), vec![".id".to_string()]);
        let mut packs = [TypePackArgument::positional(0, vec![keyed])];
        let arguments = &mut [Argument::NoResult];
        let program = &checked.program;
        program.normalize_service_arguments(row, arguments, &mut packs);
        assert_eq!(packs[0].types, std::slice::from_ref(&plain), "{weight}");
    }
}

const INSTANCE_CALLS: [&str; 4] = [
    "checked(value)",
    "apply(checked<i64>, value)",
    "apply(fn(inner) => checked(inner), value)",
    "relay(value)",
];

/// GEN-8, GEN-13, TYPE-18, EXPR-1: either spelling requests the same
/// specialization, and writing both produces just one request.
#[test]
fn standalone_instantiation_deduplicates_grouped_type_queries() {
    let definition = "const fn tagged<const K: Type>() -> Type => K\n";
    let ungrouped = "instantiate tagged<type(1)>\n";
    let grouped = "instantiate tagged<(type(1))>\n";
    for source in [
        format!("{definition}{ungrouped}"),
        format!("{definition}{grouped}"),
        format!("{definition}{ungrouped}{grouped}"),
    ] {
        let checked = module(&source);
        assert_eq!(checked.summary(), NONE, "{}", checked.report);
        let requests = &checked.modules()[0].instantiation_requests;
        let [request] = requests.as_slice() else {
            panic!("expected one specialization for {source}, got {requests:?}");
        };
        let target = &checked.program.modules[request.target.0].declarations[request.target.1];
        assert_eq!(target.name, "tagged");
        assert!(
            matches!(
                request.generics.as_slice(),
                [Argument::Constant(Constant {
                    value: ConstantValue::Type(ty),
                    ..
                })] if **ty == Type::Scalar(Scalar::I64)
            ),
            "expected the i64 descriptor for {source}, got {:?}",
            request.generics,
        );
    }
}

/// GEN-5, GEN-6, GEN-8d: the candidate gives the nullable success,
/// so its U is the payload's element type.
#[test]
fn a_nullable_success_binds_inside_the_requested_result() {
    let checked = module(concat!(
        "operator op<T>(x: T) -> result<T?, error>\n",
        "impl const fn op<U>(x: U) -> U? => x\n",
        "instantiate op<i64>\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    let requests = &checked.modules()[0].instantiation_requests;
    assert_eq!(requests.len(), 1);
    assert_eq!(
        requests[0].generics,
        [Argument::Type(Type::Scalar(Scalar::I64))]
    );
}

/// Generic argument values in request order, retaining non-integer
/// positions so that a later default cannot shift into one of them.
fn requested_values(module: &hgl_analyser::Module) -> Vec<Vec<Option<i64>>> {
    let value = |argument: &Argument| match argument {
        Argument::Constant(Constant {
            value: ConstantValue::Int(value),
            ..
        }) => Some(*value),
        Argument::Constant(Constant {
            value: ConstantValue::Bool(value),
            ..
        }) => Some(i64::from(*value)),
        _ => None,
    };
    module
        .instantiation_requests
        .iter()
        .map(|request| request.generics.iter().map(value).collect())
        .collect()
}

/// GEN-8a, GEN-2d: a request takes the defaults a call that writes the same
/// arguments takes, each worked out from the parameters before it: a
/// function's, a candidate's own, and the operator's where the candidate
/// writes none (GEN-6g). `_` retains its parameter, and takes none.
#[test]
fn a_request_works_out_the_defaults_it_takes() {
    let typed = |size| vec![vec![None, Some(size)]];
    let one = |values: &[i64]| vec![values.iter().copied().map(Some).collect::<Vec<_>>()];
    let own = concat!(
        "operator op<const a: i64>(x: i64) -> i64\n",
        "impl const fn op<const a: i64, const b: i64 = 10 // a>(x: i64) -> i64 => x + b\n",
    );
    let theirs = concat!(
        "operator op<const a: i64, const b: i64 = 10 // a>(x: i64) -> i64\n",
        "impl const fn op<const a: i64, const b: i64>(x: i64) -> i64 => x + b\n",
    );
    let both = concat!(
        "operator op<const a: i64, const b: i64 = 10 // a>(x: i64) -> i64\n",
        "impl const fn op<const a: i64, const b: i64 = 3>(x: i64) -> i64 => x + b\n",
    );
    let share = "const fn op<const a: i64, const b: i64 = 100 // a>() -> i64 => b\n";
    let wired = "fn op<const a: i64, const b: i64 = a * 2>(x: i64) -> i64 => x + b\n";
    let bound = "const fn op<const a: i64, const b: i64 = 4>() -> i64 requires b == a => b\n";
    let public = concat!(
        "operator op<const a: i64, const b: i64 = 3>(x: i64) -> i64 requires a != b\n",
        "impl const fn op<const a: i64, const b: i64>(x: i64) -> i64 => x + b\n",
    );
    // GEN-3c, GEN-8d, CTRL-10: the selected k supplies n before the
    // implementation can use its own default size.
    let conditional_size = concat!(
        "operator op<const D: i64, const k: i64 = if D == 0 { 2 } else { 4 }, const n: i64>(x: i64) -> list<i64, n> requires n == k\n",
        "impl const fn op<const D: i64, const n: i64 = 5>(x: i64) -> list<i64, n> => [for i in 0..<n: x]\n",
    );
    let sized = concat!(
        "operator op<T, const size: i64 = 3>(x: T) -> list<T, size>\n",
        "impl const fn op<T, const size: i64>(x: T) -> list<T, size> => [for i in 0..<size: x]\n",
    );
    // GEN-8d: the operator's default takes part in the output a call asks
    // for, so it decides a size the result names, and no other.
    let output = concat!(
        "operator op<T, const size: i64 = 3>(x: T) -> list<T, size>\n",
        "impl const fn op<T, const size: i64 = 5>(x: T) -> list<T, size> => [for i in 0..<size: x]\n",
        "const fn call() -> list<f64, 3> {\n    let made = op<f64>(1.0)\n    return made\n}\n",
    );
    let unnamed = concat!(
        "operator op<T, const size: i64 = 3>(x: T) -> i64\n",
        "impl const fn op<T, const size: i64 = 5>(x: T) -> i64 => size\n",
    );
    // EXPR-6: `||` skips its right operand.
    let skipped =
        "const fn op<const a: i64, const b: bool = a == 0 || (10 // a) == 5>() -> bool => b\n";
    // GEN-2d: the operator's `requires` binds before any default is taken.
    let bound_public = concat!(
        "operator op<const a: i64, const b: i64 = 10 // a>(x: i64) -> i64 requires b == a\n",
        "impl const fn op<const a: i64, const b: i64>(x: i64) -> i64 => x + b\n",
    );
    let bound_own = concat!(
        "operator op<const a: i64>(x: i64) -> i64\n",
        "impl const fn op<const a: i64, const b: i64 = 10 // a>(x: i64) -> i64 requires b == a => x + b\n",
    );
    // GEN-5, GEN-8d: the output requested binds before the inputs.
    let input = concat!(
        "operator op<T, const size: i64 = 3>(x: list<T, size>) -> list<T, size>\n",
        "impl const fn op<T, const size: i64 = 5>(x: list<T, size>) -> list<T, size> => x\n",
    );
    // GEN-5, GEN-8d: a candidate giving the payload still binds
    // the requested size before the open input can occupy its slot.
    let wrapped = concat!(
        "operator op<T, const size: i64 = 3>(x: list<T, size>) -> list<T, size>?\n",
        "impl const fn op<T, const size: i64 = 5>(x: list<T, size>) -> list<T, size> => x\n",
    );
    let success = concat!(
        "operator op<T, const size: i64 = 3>(x: list<T, size>) -> result<list<T, size>, error>\n",
        "impl const fn op<T, const size: i64 = 5>(x: list<T, size>) -> list<T, size> => x\n",
    );
    // GEN-6b: both declarations agree on the nullable input.
    let nullable = concat!(
        "operator op<T, const n: i64 = 3>(x: T, y: T?) -> T?\n",
        "impl const fn op<U, const n: i64>(x: U, y: U?) -> U requires U in {i64} => x\n",
    );
    // GEN-15: the operator's `requires` reads a parameter the candidate
    // does not declare, and drops a candidate whose default would fail.
    let undeclared = concat!(
        "operator op<const a: i64, const b: i64 = 3>(x: i64) -> i64 requires a != b\n",
        "impl const fn op<const a: i64>(x: i64) -> i64 => x\n",
    );
    let guarded = concat!(
        "operator op<const a: i64, const c: i64 = 1>(x: i64) -> i64 requires a != 0\n",
        "impl const fn op<const a: i64, const b: i64 = 10 // a>(x: i64) -> i64 => b\n",
    );
    let guarded_public = concat!(
        "operator op<const a: i64, const b: i64 = 10 // a>(x: i64) -> i64 requires a != 0\n",
        "impl const fn op<const a: i64, const b: i64>(x: i64) -> i64 => x + b\n",
    );
    // GEN-6g: a default of the operator's own parameters.
    let inherited = concat!(
        "operator op<T, const a: i64 = 2, const b: i64 = 10 // a>(x: T) -> i64\n",
        "impl const fn op<T, const b: i64>(x: T) -> i64 => b\n",
    );
    let cases = [
        ("skip_zero", skipped, "op<0>", one(&[0, 1])),
        ("skip_true", skipped, "op<2>", one(&[2, 1])),
        ("skip_false", skipped, "op<5>", one(&[5, 0])),
        ("public_bound_zero", bound_public, "op<0>", one(&[0, 0])),
        ("public_bound_match", bound_public, "op<4>", one(&[4, 4])),
        ("public_bound_hole", bound_public, "op<4, _>", vec![]),
        ("own_bound_zero", bound_own, "op<0>", one(&[0, 0])),
        ("wrapped_default", wrapped, "op<f64>", typed(3)),
        ("success_default", success, "op<f64>", typed(3)),
        ("input_default", input, "op<f64>", typed(3)),
        ("input_explicit", input, "op<f64, 4>", typed(4)),
        ("input_hole", input, "op<f64, _>", vec![]),
        ("nullable_default", nullable, "op<i64>", typed(3)),
        ("undeclared_taken", undeclared, "op<1>", one(&[1])),
        ("undeclared_excluded", undeclared, "op<3>", vec![]),
        ("undeclared_explicit", undeclared, "op<3, 4>", one(&[3])),
        ("guarded_excluded", guarded, "op<0>", vec![]),
        ("guarded_taken", guarded, "op<5>", one(&[5, 2])),
        ("guarded_public_excluded", guarded_public, "op<0>", vec![]),
        (
            "guarded_public_taken",
            guarded_public,
            "op<5>",
            one(&[5, 2]),
        ),
        ("inherited_default", inherited, "op<i64>", typed(5)),
        ("inherited_explicit", inherited, "op<i64, 5>", typed(2)),
        ("conditional_true", conditional_size, "op<0>", one(&[0, 2])),
        ("conditional_false", conditional_size, "op<1>", one(&[1, 4])),
        ("output_default", output, "op<f64>", typed(3)),
        ("output_explicit", output, "op<f64, 5>", typed(5)),
        ("output_hole", output, "op<f64, _>", vec![]),
        ("unnamed_default", unnamed, "op<f64>", typed(5)),
        ("sized_default", sized, "op<f64>", typed(3)),
        ("sized_explicit", sized, "op<f64, 5>", typed(5)),
        ("sized_hole", sized, "op<f64, _>", vec![]),
        ("own_default", own, "op<5>", one(&[5, 2])),
        ("own_hole", own, "op<_>", vec![]),
        ("theirs_default", theirs, "op<5>", one(&[5, 2])),
        ("theirs_explicit", theirs, "op<0, 4>", one(&[0, 4])),
        ("theirs_hole", theirs, "op<5, _>", vec![]),
        ("theirs_zero_hole", theirs, "op<0, _>", vec![]),
        ("both_default", both, "op<0>", one(&[0, 3])),
        ("share_default", share, "op<5>", one(&[5, 20])),
        ("share_explicit", share, "op<0, 4>", one(&[0, 4])),
        ("share_second_hole", share, "op<5, _>", vec![]),
        ("share_first_hole", share, "op<_>", vec![]),
        ("wired_default", wired, "op<5>", one(&[5, 10])),
        ("bound_default", bound, "op<1>", one(&[1, 1])),
        ("public_taken", public, "op<1>", one(&[1, 3])),
        ("public_excluded", public, "op<3>", vec![]),
    ];
    // UNIT-1: each module defines its own op and imports no other row.
    // Requests in different rows cannot be deduplicated against one another.
    // each_ref borrows the array, keeping the expectations for the assertions.
    let sources = cases.each_ref().map(|(name, definition, request, _)| {
        (
            format!("{name}.hgl"),
            format!("module {name}\n{definition}instantiate {request}\n"),
        )
    });
    let files = sources
        .each_ref()
        .map(|(file, text)| (file.as_str(), text.as_str()));
    let checked = common::check(&files);
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    for (name, definition, request, expected) in cases {
        let module = checked
            .program
            .module(name)
            .unwrap_or_else(|| panic!("missing module {name}"));
        assert_eq!(
            requested_values(module),
            expected,
            "{name}: {definition}{request}"
        );
    }
}

/// GEN-8, GEN-3, GEN-15: judge concrete requests and leave holes open.
/// A matching non-generic candidate is admissible without an instance.
#[test]
fn a_concrete_request_requires_an_admissible_target() {
    let checked = module(concat!(
        "const fn id<T>(x: T) -> T requires T in {i64, f64} => x\n",
        "operator pick<T>(x: T) -> i64\n",
        "impl const fn pick(x: i64) -> i64 => x\n",
        "operator same<const a: i64, const b: i64>(x: i64) -> i64 requires b == a\n",
        "impl const fn same<const a: i64, const b: i64>(x: i64) -> i64 => x + b\n",
        "instantiate id<str>, id<_>, id<i64>\n",
        "instantiate pick<str>, pick<_>, pick<i64>\n",
        "instantiate same<4, 5>\n",
    ));
    let summary = checked.summary();
    assert_eq!(summary.len(), 3, "{}", checked.report);
    for (line, code) in summary.iter().zip([
        "constraint/requires.unmet",
        "operator/operator.no_candidate",
        "operator/operator.no_candidate",
    ]) {
        assert!(line.contains(code), "{}", checked.report);
    }
    let [request] = checked.modules()[0].instantiation_requests.as_slice() else {
        panic!("expected just id<i64>: {}", checked.report);
    };
    assert_eq!(
        request.generics,
        [Argument::Type(Type::Scalar(Scalar::I64))]
    );
}

/// GEN-5, GEN-6, GEN-8: a closed request rejects an incompatible candidate
/// signature. An `any` input may still leave candidate inference open.
#[test]
fn a_request_distinguishes_open_inference_from_incompatible_signatures() {
    let checked = module(concat!(
        "operator inspect_any<R>(value: any) -> i64\n",
        "impl const fn inspect_any<R, T>(value: any) -> i64 => 7\n",
        "operator nested<T, const N: i64>(values: list<list<T, N>>) -> i64\n",
        "impl const fn nested<U>(values: list<list<U, 3>>) -> i64 => 0\n",
        "operator nullable<T, R>(value: T) -> R\n",
        "impl const fn nullable<U>(value: U) -> U? => null\n",
        "operator sized<T, R>(value: T) -> R\n",
        "impl const fn sized<U>(value: U) -> list<U> => []\n",
        "abstract struct Base { x: i64 }\n",
        "struct Child : Base { y: i64 }\n",
        "operator child_only<T>(value: T, other: T) -> i64\n",
        "impl const fn child_only(value: Child, other: Child) -> i64 => 0\n",
        "instantiate inspect_any<i64>\n",
        "instantiate nested<i64, 2>\n",
        "instantiate nullable<i64, i64>\n",
        "instantiate sized<i64, list<i64, 2>>\n",
        "instantiate child_only<Base>\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:15:13 operator/operator.no_candidate GEN-8",
            "m.hgl:16:13 operator/operator.no_candidate GEN-8",
            "m.hgl:17:13 operator/operator.no_candidate GEN-8",
            "m.hgl:18:13 operator/operator.no_candidate GEN-8",
        ],
        "{}",
        checked.report
    );
    assert!(checked.modules()[0].instantiation_requests.is_empty());
}

/// FN-4, GEN-8: a paired request succeeds if either role admits it.
#[test]
fn a_paired_request_keeps_the_role_whose_requirement_holds() {
    let checked = module(concat!(
        "const fn paired<T>(value: T) -> T requires T == i64 => value\n",
        "fn paired<T>(value: T) -> T requires T == str => value\n",
        "instantiate paired<str>, paired<i64>, paired<bool>\n",
    ));
    let summary = checked.summary();
    assert_eq!(summary.len(), 1, "{}", checked.report);
    assert!(summary[0].contains("requires.unmet"), "{}", checked.report);
    assert_eq!(checked.modules()[0].instantiation_requests.len(), 2);
}

/// GEN-8, GEN-10: the ability to materialize a signature does not
/// determine whether a written operator request can be rejected.
#[test]
fn concrete_operator_requests_check_admission_for_packs_and_callbacks() {
    let checked = module(concat!(
        "operator packed<...Ts>(args: ...Ts) -> i64\n",
        "operator guarded<T>(value: T, f: const fn(i64) -> i64) -> i64\n",
        "impl const fn guarded<T>(value: T, f: const fn(i64) -> i64) -> i64 requires T == i64 => f(0)\n",
        "instantiate packed<i64, str>\n",
        "instantiate guarded<str>, guarded<i64>\n",
    ));
    let summary = checked.summary();
    assert_eq!(summary.len(), 2, "{}", checked.report);
    assert!(
        summary
            .iter()
            .all(|line| line.contains("operator.no_candidate")),
        "{}",
        checked.report
    );
    assert!(checked.modules()[0].instantiation_requests.is_empty());
}

/// GEN-6, GEN-8: compare a written pack with the homogeneous candidate
/// one entry at a time, using that candidate's cardinality bounds.
#[test]
fn a_written_pack_checks_homogeneous_candidate_entries_and_bounds() {
    let checked = module(concat!(
        "operator place<...As>(parts: ...As) -> i64\n",
        "impl const fn place(parts: ...str{2}) -> i64 => 1\n",
        "instantiate place<str, str>, place<str>, place<str, i64>\n",
    ));
    let summary = checked.summary();
    assert_eq!(summary.len(), 2, "{}", checked.report);
    assert!(
        summary
            .iter()
            .all(|line| line.contains("operator.no_candidate")),
        "{}",
        checked.report
    );
    assert!(checked.modules()[0].instantiation_requests.is_empty());
}

/// GEN-8b: a named pack stays open and leaves the written type for T.
#[test]
fn a_named_pack_does_not_consume_the_following_written_type() {
    let checked = module(concat!(
        "operator named<...Fields, T>(named: ...{Fields}) -> T requires T == str\n",
        "impl const fn named<...Fields>(named: ...{Fields}) -> str => \"s\"\n",
        "instantiate named<str>, named<i64>\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:4:25 operator/operator.no_candidate GEN-8"],
        "{}",
        checked.report
    );
    assert!(checked.modules()[0].instantiation_requests.is_empty());
}

/// GEN-3, GEN-8: compare a computed operand with the concrete values that
/// the request writes before deciding whether to materialize an instance.
#[test]
fn a_request_evaluates_a_computed_requirement() {
    let checked = module(concat!(
        "const fn op<const a: i64, const b: i64>() -> i64 requires b == a + 1 => b\n",
        "instantiate op<1, 2>, op<1, 5>\n",
    ));
    let summary = checked.summary();
    assert_eq!(summary.len(), 1, "{}", checked.report);
    assert!(summary[0].contains("requires.unmet"), "{}", checked.report);
    assert_eq!(
        requested_values(checked.modules()[0]),
        [vec![Some(1), Some(2)]]
    );
}

/// GEN-8a, GEN-8c, GEN-2d: a request whose default fails, or is not of the
/// type the request gives, rejects as the call does, and names the
/// candidate. One a `requires` drops takes no default (GEN-5).
#[test]
fn a_request_whose_default_fails_is_rejected() {
    let checked = module(concat!(
        "operator own<const a: i64>(x: i64) -> i64\n",
        "impl const fn own<const a: i64, const b: i64 = 10 // a>(x: i64) -> i64 => x + b\n",
        "operator theirs<const a: i64, const b: i64 = 10 // a>(x: i64) -> i64\n",
        "impl const fn theirs<const a: i64, const b: i64>(x: i64) -> i64 => x + b\n",
        "operator dropped<const a: i64, const b: i64 = 10 // a>(x: i64) -> i64\n",
        "impl const fn dropped<const a: i64>(x: i64) -> i64 => x + a\n",
        "operator guarded<const a: i64>(x: i64) -> i64\n",
        "impl const fn guarded<const a: i64, const b: i64 = 10 // a>(x: i64) -> i64 requires a != 0 => b\n",
        "const fn share<const a: i64, const b: i64 = 100 // a>() -> i64 => b\n",
        "fn wired<const a: i64, const b: i64 = 10 % a>(x: i64) -> i64 => x + b\n",
        "const fn typed<T, const b: T = 2>(x: T) -> T => b\n",
        "instantiate own<0>\n",
        "instantiate theirs<0>\n",
        "instantiate dropped<0>\n",
        "instantiate guarded<0>\n",
        "instantiate share<0>, share<5>\n",
        "instantiate wired<0>\n",
        "instantiate typed<str>, typed<i64>\n",
        "operator asks<const a: i64, const b: i64 = 10 // a>(x: i64) -> list<i64, b>\n",
        "impl const fn asks<const a: i64, const b: i64 = 5>(x: i64) -> list<i64, b> => [for i in 0..<b: x]\n",
        "instantiate asks<0>, asks<5>\n",
        "enum Side { buy = 1 }\n",
        "const fn pick<const n: i64, const s: Side = Side(n)>() -> Side => s\n",
        "instantiate pick<7>, pick<1>\n",
        "operator fits<T, const b: T = 2>(x: T) -> T\n",
        "impl const fn fits<T, const b: T>(x: T) -> T => b\n",
        "instantiate fits<str>, fits<f64>\n",
        "operator unread<T, const a: i64 = 0, const b: i64 = 10 // a>(x: T) -> T\n",
        "impl const fn unread<T>(x: T) -> T => x\n",
        "instantiate unread<i64>, unread<i64, 5>\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:13:13 type/generic.argument_constant GEN-8",
            "m.hgl:14:13 type/generic.argument_constant GEN-8",
            "m.hgl:15:13 type/generic.argument_constant GEN-8",
            "m.hgl:16:13 operator/operator.no_candidate GEN-8",
            "m.hgl:17:13 type/generic.argument_constant GEN-8",
            "m.hgl:18:13 type/generic.argument_constant GEN-8",
            "m.hgl:19:13 type/type.mismatch GEN-13",
            "m.hgl:22:13 type/generic.argument_constant GEN-8",
            "m.hgl:25:13 type/generic.argument_constant GEN-8",
            "m.hgl:28:13 type/type.mismatch GEN-13",
            "m.hgl:31:13 type/generic.argument_constant GEN-8",
        ],
        "{}",
        checked.report
    );
    assert_eq!(
        checked.report.matches("takes the default").count(),
        4,
        "{}",
        checked.report
    );
}

/// GEN-8, TYPE-18: evaluate the whole deferred constant in the request's
/// scope after checking its cold operands.
#[test]
fn standalone_instantiation_evaluates_the_deferred_constant() {
    let checked = module(concat!(
        "const fn accept<const K: bool>() -> bool => K\n",
        "const fn number() -> i64 => 1\n",
        "instantiate accept<(type(number()) == type(2))>\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    let requests = &checked.modules()[0].instantiation_requests;
    let [request] = requests.as_slice() else {
        panic!("expected one specialization, got {requests:?}");
    };
    assert!(matches!(
        request.generics.as_slice(),
        [Argument::Constant(Constant {
            value: ConstantValue::Bool(true),
            ..
        })]
    ));
}

/// FN-19: a computed entry has the pass's type. A written argument
/// still takes its place's type (EXPR-5, TYPE-7, TYPE-14).
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn computed_pack_entries_have_no_callee_type_context() {
    let definitions = r#"
enum Mode { slow, fast }
const fn speed(mode: Mode) -> i64 => if mode == Mode.fast { 2 } else { 1 }
const fn half(x: f64) -> f64 => x / 2.0
const fn maybe(x: i64?) -> i64 => if x == null { 5 } else { 6 }
const fn size(xs: list<i64>) -> i64 => 7
"#;
    let written = module(&format!(
        "{definitions}test written {{\n    speed(.fast)\n    half(3)\n    maybe(null)\n    size([])\n}}\n"
    ));
    assert_eq!(written.summary(), NONE, "{}", written.report);
    for (function, entry, result, code) in [
        ("speed", ".fast", "i64", "type/enum.context_type"),
        ("half", "3", "f64", "type/type.mismatch"),
        ("maybe", "null", "i64", "type/null.context_type"),
        ("size", "[]", "i64", "type/sequence.context_type"),
    ] {
        let pack = format!("{{for key in arg_keys(A): if key == 0 {{ {entry} }}}}");
        for body in [
            format!("=> {function}(...{pack})"),
            format!("{{\n    let given = {pack}\n    return {function}(...given)\n}}"),
        ] {
            let found = module(&format!(
                "{definitions}const fn through<...A>(items: ...A) -> {result} {body}\n\
                 test computed {{ through(1) }}\n"
            ));
            assert_eq!(found.findings.len(), 1, "{body}: {}", found.report);
            assert_eq!(found.findings[0].code, code, "{body}: {}", found.report);
        }
    }
}

/// FN-19, CTRL-16, TYPE-18: a nested guard uses each computed entry's type.
#[test]
fn computed_entries_resolve_nested_type_guards_per_pass() {
    let checked = module(
        r#"const fn pair(number: i64, text: str) -> i64 => number
const fn through<...Ts>(items: ...Ts) -> i64 =>
    pair(...{for k in arg_keys(Ts): if k >= 0 {
        let entry = if type(items[k]) == type("") { "text" } else { 1 }
        entry
    }})
test computed { through(1, "x") }
"#,
    );
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// UNIT-12: reusing a pass name reports the duplicate alone.
#[test]
fn duplicated_pack_pass_names_report_only_the_duplicate() {
    let checked = module(
        "const fn one(a: i64 = 0) -> i64 => a\n\
         const fn abc(a: i64, b: i64, c: i64) -> i64 => a * 100 + b * 10 + c\n\
         const fn shadow<...A>(items: ...A) -> i64 =>\n    \
             abc(...{for k in arg_keys(A): one(...{for k in arg_keys(A): if k == 2 { items[k] }})})\n\
         test computed { shadow(1, 2, 3) }\n",
    );
    assert_eq!(checked.findings.len(), 1, "{}", checked.report);
    assert_eq!(checked.findings[0].code, "name/name.duplicate");
}

/// GEN-7, FN-15: each route to the same instance checks its candidate's
/// `var` argument even when every candidate gives the same result type.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn selected_arguments_are_checked_through_functions_and_forwarded_packs() {
    let definitions = concat!(
        "operator update<T>(value: T) -> i64\n",
        "impl const fn update<T>(value: T) -> i64 => 1\n",
        "impl const fn update(var value: i64) -> i64 {\n",
        "    value = value + 1\n",
        "    return 2\n",
        "}\n",
        "const fn checked<T>(value: T) -> i64 => update(value)\n",
        "const fn apply(f: const fn(i64) -> i64, x: i64) -> i64 => f(x)\n",
        "const fn relay<...Args>(values: ...Args) -> i64 => checked(...values)\n",
    );
    for call in [
        "checked(1)",
        "apply(checked<i64>, 1)",
        "apply(fn(value) => checked(value), 1)",
        "relay(1)",
    ] {
        let checked = module(&format!("{definitions}test invoke {{ {call} }}\n"));
        assert_eq!(checked.findings.len(), 1, "{call}: {}", checked.report);
        let finding = &checked.findings[0];
        assert_eq!(
            (finding.code.as_str(), finding.rule),
            ("name/binding.immutable", "FN-15"),
            "{call}: {}",
            checked.report,
        );
        let column = 15 + call.find("checked").unwrap_or(0);
        assert_eq!(
            finding.at,
            format!("m.hgl:11:{column}"),
            "{}",
            checked.report
        );
        assert!(
            checked.report.contains("`checked<i64>`"),
            "{}",
            checked.report
        );
        assert!(
            checked.report.contains("this call makes the instance"),
            "{}",
            checked.report
        );
    }
    let accepted = module(&format!(
        "{definitions}test invoke {{\n    assert checked(\"value\") == 1\n    assert relay(\"value\") == 1\n}}\n"
    ));
    assert_eq!(accepted.summary(), NONE, "{}", accepted.report);
}

/// FN-19, CTRL-16 and GEN-7: the selected pass has ordinary argument
/// checking. An unselected branch is never checked.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn computed_pack_passes_check_selected_calls_at_the_making_call() {
    for (entry, codes) in [
        ("ident_i(cb)", &["type/function.value"][..]),
        ("holder(x: cb).x", &["type/function.value"][..]),
        (
            "identity(1, 2, 3)",
            &["type/argument.unexpected", "type/argument.unexpected"][..],
        ),
        (
            "if k == 0 { cb(args[k]) } else { identity(1, 2, 3) }",
            &[][..],
        ),
        (
            "if k == \"named\" { identity(1, 2, 3) } else { cb(args[k]) }",
            &[][..],
        ),
        (
            "if \"named\" != (k) { cb(args[k]) } else { identity(1, 2, 3) }",
            &[][..],
        ),
        (
            "if k == 0 { identity(1, 2, 3) } else { cb(args[k]) }",
            &["type/argument.unexpected", "type/argument.unexpected"][..],
        ),
    ] {
        let checked = module(&format!(
            "const fn identity(x: i64) -> i64 => x\n\
             const fn ident_i(x: i64) -> i64 => x\n\
             struct holder {{ x: i64 }}\n\
             const fn over<...A>(cb: const fn(i64) -> i64, args: ...A) -> i64 =>\n\
                 identity(...{{for k in arg_keys(A): {entry}}})\n\
             test invoke {{ over(identity, 5) }}\n"
        ));
        let reported: Vec<_> = checked
            .findings
            .iter()
            .map(|finding| (finding.at.as_str(), finding.code.as_str()))
            .collect();
        let expected: Vec<_> = codes.iter().map(|code| ("m.hgl:7:15", *code)).collect();
        assert_eq!(reported, expected, "{entry}: {}", checked.report);
        if !codes.is_empty() {
            assert!(
                checked.report.contains("`over<[i64]>`"),
                "{}",
                checked.report
            );
            assert!(
                checked.report.contains("the instance's body rejects here"),
                "{}",
                checked.report
            );
        }
    }
}

/// FN-1, FN-19a: the instance supplies the ordinary const parameter
/// that selects the entry or leaves the receiving default in place.
#[test]
fn computed_pack_passes_read_const_conditions_in_the_instance() {
    let checked = module(concat!(
        "const fn pick(value: i64 = 3) -> i64 => value\n",
        "const fn collect<...Ts>(const keep: bool, items: ...Ts) -> i64 =>\n",
        "    pick(...{for key in arg_keys(Ts): if keep { items[key] }})\n",
        "test invoke {\n",
        "    assert collect(true, 5) == 5\n",
        "    assert collect(false, \"unused\") == 3\n",
        "}\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// GEN-7: a call reached only through a computed entry sees the result
/// type its selected candidate gives. Its error reports both instances.
#[test]
fn a_computed_pack_entry_checks_its_nested_instance() {
    for (extent, rejects) in [(2, false), (3, true)] {
        let checked = module(&format!(
            "operator items_of<T, C>(value: T) -> C\n\
             impl const fn items_of<T>(value: T) -> list<i64, 2> => [1, 2]\n\
             impl const fn items_of(value: i64) -> list<i64, 3> => [value, value + 1, value + 2]\n\
             operator marker<T, C>(value: T) -> C\n\
             impl const fn marker<T>(value: T) -> list<i64, 1> => [9]\n\
             impl const fn marker(value: list<i64, {extent}>) -> set<i64> => {{3,}}\n\
             const fn first<T>(value: T) -> i64 => marker(value)[0]\n\
             const fn take_one(x: i64) -> i64 => x\n\
             const fn over<...A>(xs: ...A) -> i64 =>\n\
                 take_one(...{{for k in arg_keys(A): first(items_of(xs[k]))}})\n\
             test invoke {{ over(5) }}\n"
        ));
        if rejects {
            assert_eq!(
                checked.summary(),
                ["m.hgl:12:15 type/type.mismatch EXPR-7"],
                "{}",
                checked.report
            );
            for instance in ["first<list<i64, 3>>", "over<[i64]>"] {
                assert!(checked.report.contains(instance), "{}", checked.report);
            }
        } else {
            assert_eq!(checked.summary(), NONE, "{}", checked.report);
        }
    }
}

/// GEN-7: each distinct outer caller gets one report with its call chain.
#[test]
fn a_rejected_instance_reports_each_making_call() {
    let checked = module(concat!(
        "operator update<T>(value: T) -> i64\n",
        "impl const fn update<T>(value: T) -> i64 => 1\n",
        "impl const fn update(var value: i64) -> i64 => value\n",
        "const fn checked<T>(value: T) -> i64 => update(value)\n",
        "const fn forward<T>(value: T) -> i64 => checked(value)\n",
        "const fn relay<...Args>(values: ...Args) -> i64 => checked(...values)\n",
        "test invoke {\n",
        "    checked(1)\n",
        "    forward(2)\n",
        "    relay(3)\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:9:5 name/binding.immutable FN-15",
            "m.hgl:10:5 name/binding.immutable FN-15",
            "m.hgl:11:5 name/binding.immutable FN-15",
        ],
        "{}",
        checked.report
    );
    assert!(
        checked.report.contains("`checked<i64>`"),
        "{}",
        checked.report
    );
    assert_eq!(
        checked
            .report
            .matches("this call makes the instance")
            .count(),
        5,
        "{}",
        checked.report
    );
    for instance in ["forward<i64>", "relay<[i64]>"] {
        assert!(
            checked
                .report
                .contains(&format!("this call makes the instance `{instance}`")),
            "{}",
            checked.report
        );
    }
}

/// GEN-7, FN-1 and FN-3: the selected candidate can require a constant
/// in value code or a fixed value in composition.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn selected_constants_are_checked_through_functions_and_forwarded_packs() {
    let candidates = concat!(
        "operator update<T>(value: T) -> i64\n",
        "impl const fn update<T>(value: T) -> i64 => 1\n",
        "impl const fn update(const value: i64) -> i64 => value\n",
    );
    for (phase, diagnosis) in [
        ("const ", "type/argument.constant FN-1"),
        ("", "phase/connection.as_constant FN-3"),
    ] {
        for call in INSTANCE_CALLS {
            let checked = module(&format!(
                "{candidates}\
                 {phase}fn checked<T>(value: T) -> i64 => update(value)\n\
                 {phase}fn apply(f: {phase}fn(i64) -> i64, value: i64) -> i64 => f(value)\n\
                 {phase}fn relay<...Args>(values: ...Args) -> i64 => checked(...values)\n\
                 {phase}fn invoke(value: i64) -> i64 => {call}\n"
            ));
            let column = 33 + phase.len() + call.find("checked").unwrap_or(0);
            assert_eq!(
                checked.summary(),
                [format!("m.hgl:8:{column} {diagnosis}")],
                "{call}: {}",
                checked.report
            );
            assert!(
                checked.report.contains("`checked<i64>`"),
                "{}",
                checked.report
            );
            assert!(
                checked.report.contains("this call makes the instance"),
                "{}",
                checked.report
            );
        }
    }
}

/// GEN-7 and EXPR-14: a configuration can lose its fixed value when its
/// deferred call selects a temporal candidate.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn selected_settings_are_checked_through_functions_and_forwarded_packs() {
    let definitions = concat!(
        "operator helper<T>(input: list<T>) -> f64\n",
        "impl const fn helper<T>(input: list<T>) -> f64 => 0.1\n",
        "impl fn helper(input: list<i64>) -> f64 { when { return 0.1 } }\n",
        "const fn near{abs: f64}(a: f64, b: f64) -> bool => a =={abs: abs} b\n",
        "fn checked<T>(value: T) -> bool {\n",
        "    let fixed: list<T> = []\n",
        "    return near{abs: helper(fixed)}(2.5, 2.55)\n",
        "}\n",
        "fn apply(f: fn(i64) -> bool, value: i64) -> bool => f(value)\n",
        "fn relay<...Args>(values: ...Args) -> bool => checked(...values)\n",
    );
    for call in INSTANCE_CALLS {
        let checked = module(&format!(
            "{definitions}fn invoke(value: i64) -> bool => {call}\n"
        ));
        let column = 34 + call.find("checked").unwrap_or(0);
        assert_eq!(
            checked.summary(),
            [format!(
                "m.hgl:12:{column} phase/connection.as_constant EXPR-14"
            )],
            "{call}: {}",
            checked.report
        );
        assert!(
            checked.report.contains("`checked<i64>`"),
            "{}",
            checked.report
        );
        assert!(
            checked.report.contains("this call makes the instance"),
            "{}",
            checked.report
        );
    }
}

/// What a call calls, as the instance of it: the declaration, what its
/// generic parameters stand for, and what answers its requirements.
type Called = (usize, usize, Vec<Argument>, Vec<Answer>);

/// What each call in `body` calls, in the order the calls are met; a
/// call with no declaration selected is left out.
fn calls(body: &Body) -> Vec<Called> {
    let mut found = Vec::new();
    walk_statements(&body.statements, &mut |value: &Expr| {
        let ExprKind::Call { callee, .. } = &value.kind else {
            return;
        };
        match callee {
            Callee::Function {
                module,
                declaration,
                generics,
                requirements,
                ..
            }
            | Callee::Candidate {
                module,
                declaration,
                generics,
                requirements,
                ..
            } => found.push((
                *module,
                *declaration,
                generics.clone(),
                requirements.clone(),
            )),
            Callee::Required { .. }
            | Callee::Parameter { .. }
            | Callee::Anonymous(_)
            | Callee::DeferredOperator(_)
            | Callee::DeferredPackCall
            | Callee::DeferredValue
            | Callee::UnreadWithConnection
            | Callee::UnreadWithoutResult
            | Callee::Unread => {}
        }
    });
    found
}

/// A signature as a test reads it: `(a: f64, b: f64) -> f64`.
fn signature(signature: &Signature) -> String {
    let parameters: Vec<String> = signature
        .parameters
        .iter()
        .map(|parameter| format!("{}: {}", parameter.name, parameter.ty))
        .collect();
    let result = signature
        .result
        .as_ref()
        .map_or(String::new(), |result| format!(" -> {result}"));
    format!("({}){result}", parameters.join(", "))
}

/// A declaration as a test reads it: its name and its parameters'
/// types, `add_(f64, f64)`.
fn declared(checked: &Checked, module: usize, declaration: usize) -> String {
    let within = &checked.program.modules[module];
    let Some(Detail::Callable(read)) = within.details.get(declaration) else {
        panic!("a callable");
    };
    let types: Vec<String> = read
        .parameters
        .iter()
        .map(|parameter| parameter.ty.to_string())
        .collect();
    format!(
        "{}({})",
        within.declarations[declaration].name,
        types.join(", ")
    )
}

/// What each call in `body` calls, as a test reads it: the declaration,
/// then its generic arguments in angle brackets where it has any.
fn called(checked: &Checked, body: &Body) -> Vec<String> {
    calls(body)
        .into_iter()
        .map(|(module, declaration, generics, _)| {
            let name = declared(checked, module, declaration);
            if generics.is_empty() {
                name
            } else {
                let given: Vec<String> = generics
                    .iter()
                    .map(|argument| match argument {
                        Argument::Type(ty) => ty.to_string(),
                        Argument::Constant(constant) => constant.text.clone(),
                        Argument::NoResult => "none".to_string(),
                    })
                    .collect();
                format!("{name} <{}>", given.join(", "))
            }
        })
        .collect()
}

/// The instance the first call in the body of `name` asks for.
fn first_instance(checked: &Checked, name: &str) -> (Signature, Body) {
    let (module, declaration, generics, requirements) = calls(body(checked, name)).remove(0);
    crate::common::instance(
        &checked.program,
        (module, declaration),
        &generics,
        &requirements,
        hgl_analyser::InstanceInputs::default(),
    )
    .expect("the callee has a body")
}

/// GEN-7: a selected result reaches inferred bindings and calls that
/// use the binding's whole type.
#[test]
fn an_instance_uses_the_selected_candidates_result() {
    let checked = module(concat!(
        "operator items<T, C>(value: T) -> C\n",
        "impl const fn items<T>(value: T) -> list<i64, 2> => [1, 2]\n",
        "impl const fn items(value: i64) -> list<i64, 3> => [1, 2, 3]\n",
        "operator count<C>(values: C) -> i64\n",
        "impl const fn count(values: list<i64, 2>) -> i64 => 2\n",
        "impl const fn count(values: list<i64, 3>) -> i64 => 3\n",
        "const fn size<T>(value: T) -> i64 {\n",
        "    let values = items(value)\n",
        "    return count(values)\n",
        "}\n",
        "const fn concrete() -> i64 => size(5)\n",
    ));
    assert_eq!(checked.summary(), NONE);
    let (_, instance) = first_instance(&checked, "concrete");
    assert_eq!(instance.locals[1].ty.to_string(), "list<i64, 3>");
    assert_eq!(
        called(&checked, &instance),
        ["items(i64)", "count(list<i64, 3>)"]
    );
}

/// GEN-7 and EXPR-7: when the instance chooses a set, its bracket read
/// rejects at the making call and names the operator call in the body.
#[test]
fn an_instance_rejects_an_index_into_its_selected_set() {
    let checked = module(concat!(
        "operator items<T, C>(value: T) -> C\n",
        "impl const fn items<T>(value: T) -> list<i64, 2> => [1, 2]\n",
        "impl const fn items(value: bool) -> set<i64> => {3,}\n",
        "const fn first<T>(value: T) -> i64 => items(value)[0]\n",
        "const fn concrete() -> i64 => first(true)\n",
    ));
    assert!(checked.rejected, "{}", checked.report);
    assert_eq!(checked.findings.len(), 1, "{}", checked.report);
    assert_eq!(checked.summary(), ["m.hgl:6:31 type/type.mismatch EXPR-7"]);
    assert!(checked.report.contains("first<bool>"), "{}", checked.report);
}

/// GEN-7 and EXPR-5: a return checks the selected type of an inferred
/// local. The local has no annotation to guide the earlier selection.
#[test]
fn an_instance_rejects_a_return_of_its_selected_result() {
    let checked = module(concat!(
        "operator get_value<T, R>(value: T) -> R\n",
        "impl const fn get_value<T>(value: T) -> i64 => 5\n",
        "impl const fn get_value(value: i64) -> str => \"different\"\n",
        "const fn inferred<T>(value: T) -> i64 {\n",
        "    let answer = get_value(value)\n",
        "    return answer\n",
        "}\n",
        "const fn concrete() -> i64 => inferred(3)\n",
    ));
    assert!(checked.rejected, "{}", checked.report);
    assert_eq!(checked.summary(), ["m.hgl:9:31 type/type.mismatch EXPR-5"]);
    assert!(
        checked.report.contains("inferred<i64>"),
        "{}",
        checked.report
    );
}

/// GEN-7: a changed result can make a new instance of its consumer.
/// Checking the original consumer's instance does not check that call.
#[test]
fn an_instance_checks_the_consumer_of_its_selected_result() {
    let checked = module(concat!(
        "operator items<T, C>(value: T) -> C\n",
        "impl const fn items<T>(value: T) -> list<i64, 2> => [1, 2]\n",
        "impl const fn items(value: i64) -> list<i64, 3> => [1, 2, 3]\n",
        "operator marker<T, C>(value: T) -> C\n",
        "impl const fn marker<T>(value: T) -> list<i64, 2> => [1, 2]\n",
        "impl const fn marker(value: list<i64, 3>) -> set<i64> => {3,}\n",
        "const fn first<T>(value: T) -> i64 => marker(value)[0]\n",
        "const fn outer<T>(value: T) -> i64 {\n",
        "    let values = items(value)\n",
        "    return first(values)\n",
        "}\n",
        "const fn concrete() -> i64 => outer(5)\n",
    ));
    assert!(checked.rejected, "{}", checked.report);
    assert_eq!(checked.summary(), ["m.hgl:13:31 type/type.mismatch EXPR-7"]);
    assert!(
        checked.report.contains("first<list<i64, 3>>"),
        "{}",
        checked.report
    );
    for instance in ["first<list<i64, 3>>", "outer<i64>"] {
        assert!(
            checked
                .report
                .contains(&format!("this call makes the instance `{instance}`")),
            "{}",
            checked.report
        );
    }
}

/// GEN-7: a changed result is checked also through a function reference,
/// an anonymous body, or a forwarded pack.
#[test]
fn instances_reached_through_functions_or_packs_check_the_selected_result() {
    let definitions = concat!(
        "operator fetch<T, R>(value: T) -> R\n",
        "impl const fn fetch<T>(value: T) -> i64 => 5\n",
        "impl const fn fetch(value: i64) -> str => \"other\"\n",
        "const fn checked<T>(value: T) -> i64 {\n",
        "    let answer = fetch(value)\n",
        "    return answer\n",
        "}\n",
    );
    for (call, chain) in [
        ("apply(checked<i64>, 1)", &[][..]),
        ("apply(fn(value) => checked(value), 1)", &[][..]),
        ("relay(1)", &["relay<[i64]>"][..]),
        ("apply(via<i64>, 1)", &["relay<[i64]>", "via<i64>"][..]),
    ] {
        let checked = module(&format!(
            "{definitions}{}{}{}test invoke {{ {call} }}\n",
            "const fn apply(f: const fn(i64) -> i64, x: i64) -> i64 => f(x)\n",
            "const fn relay<...Args>(values: ...Args) -> i64 => checked(...values)\n",
            "const fn via<T>(value: T) -> i64 => relay(value)\n",
        ));
        assert_eq!(checked.findings.len(), 1, "{call}: {}", checked.report);
        let finding = &checked.findings[0];
        assert_eq!(
            (finding.code.as_str(), finding.rule),
            ("type/type.mismatch", "EXPR-5")
        );
        assert!(
            checked.report.contains("checked<i64>"),
            "{}",
            checked.report
        );
        for instance in chain {
            assert!(
                checked
                    .report
                    .contains(&format!("this call makes the instance `{instance}`")),
                "{}",
                checked.report
            );
        }
    }
}

/// GEN-7 and EXPR-7: a concrete bracket result supplies the inner call.
#[test]
fn an_indexed_type_parameter_reaches_its_instances() {
    let definitions = concat!(
        "operator fetch<T, R>(value: T) -> R\n",
        "impl const fn fetch<T>(value: T) -> i64 => 5\n",
        "impl const fn fetch(value: i64) -> str => \"other\"\n",
        "const fn checked<T>(value: T) -> i64 {\n",
        "    let answer = fetch(value)\n",
        "    return answer\n",
        "}\n",
        "const fn first<T>(value: T) -> i64 requires T in {list<i64>, list<str>} => checked(value[0])\n",
        "const fn outer<T>(value: T) -> i64 requires T in {i64, str} => first([value])\n",
    );
    let accepted = module(&format!(
        "{definitions}test invoke {{ assert outer(\"text\") == 5 }}\n"
    ));
    assert_eq!(accepted.summary(), NONE, "{}", accepted.report);
    let rejected = module(&format!("{definitions}test invoke {{ outer(3) }}\n"));
    assert_eq!(
        rejected.summary(),
        ["m.hgl:11:15 type/type.mismatch EXPR-5"]
    );
    for instance in ["checked<i64>", "first<list<i64>>", "outer<i64>"] {
        assert!(
            rejected
                .report
                .contains(&format!("this call makes the instance `{instance}`")),
            "{}",
            rejected.report
        );
    }
}

const PROVISIONAL_RESULTS: &str = concat!(
    "operator items_of<T, C>(value: T) -> C\n",
    "impl const fn items_of<T>(value: T) -> list<i64, 2> => [1, 2]\n",
    "impl const fn items_of(value: i64) -> list<i64, 3> => [1, 2, 3]\n",
    "operator marker<T, C>(value: T) -> C\n",
    "impl const fn marker<T>(value: T) -> list<i64, 1> => [9]\n",
    "impl const fn marker(value: list<i64, 2>) -> set<i64> => {3,}\n",
    "const fn first<T>(value: T) -> i64 => marker(value)[0]\n",
);

/// GEN-7: a provisional result supplies a consumer only in the instance
/// that selects it. Independent concrete calls still make instances.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn a_provisional_result_does_not_make_an_independent_instance() {
    let outer = concat!(
        "const fn outer<T>(value: T) -> i64 {\n",
        "    let items = items_of(value)\n",
        "    let alias = items\n",
        "    return first(alias)\n",
        "}\n",
    );
    let definitions = format!("{PROVISIONAL_RESULTS}{outer}");
    for suffix in [
        "",
        "test invoke { assert outer(5) == 9 }\n",
        "test invoke { let items: list<i64, 3> = [1, 2, 3]\n assert first(items) == 9 }\n",
    ] {
        let accepted = module(&format!("{definitions}{suffix}"));
        assert_eq!(accepted.summary(), NONE, "{}", accepted.report);
    }
    let rejected = module(&format!("{definitions}test invoke {{ outer(\"s\") }}\n"));
    assert_eq!(
        rejected.summary(),
        ["m.hgl:14:15 type/type.mismatch EXPR-7"]
    );
    for instance in ["first<list<i64, 2>>", "outer<str>"] {
        assert!(
            rejected
                .report
                .contains(&format!("this call makes the instance `{instance}`")),
            "{}",
            rejected.report
        );
    }
    let independent = module(&format!(
        "{definitions}const fn concrete<T>(unused: T) -> i64 {{\n    let items: list<i64, 2> = [1, 2]\n    return first(items)\n}}\n"
    ));
    assert_eq!(
        independent.summary(),
        ["m.hgl:16:12 type/type.mismatch EXPR-7"]
    );
    let called = module(&format!(
        "{definitions}\
         const fn concrete<T>(value: T) -> i64 {{\n\
             let changed = items_of(value)\n\
             let items: list<i64, 2> = [1, 2]\n\
             return first(items)\n\
         }}\n\
         test invoke {{ concrete(5) }}\n"
    ));
    assert_eq!(
        called.summary(),
        ["m.hgl:17:8 type/type.mismatch EXPR-7"],
        "{}",
        called.report
    );
    let callbacks = format!(
        "{definitions}\
         const fn apply<T>(f: const fn(T) -> i64, items: T) -> i64 => f(items)\n\
         const fn by_reference<T>(value: T) -> i64 {{\n\
             let items = items_of(value)\n\
             return apply(first, items)\n\
         }}\n"
    );
    for suffix in ["", "test invoke { assert by_reference(5) == 9 }\n"] {
        let accepted = module(&format!("{callbacks}{suffix}"));
        assert_eq!(accepted.summary(), NONE, "{}", accepted.report);
    }
    let rejected = module(&format!(
        "{callbacks}test invoke {{ by_reference(\"s\") }}\n"
    ));
    assert_eq!(
        rejected.summary(),
        ["m.hgl:19:15 type/type.mismatch EXPR-7"],
        "{}",
        rejected.report
    );
    let forwarded = format!(
        "{definitions}\
         const fn relay<...A>(items: ...A) -> i64 => first(...items)\n\
         const fn by_pack<T>(value: T) -> i64 {{\n\
             let items = items_of(value)\n\
             return relay(items)\n\
         }}\n"
    );
    for suffix in ["", "test invoke { assert by_pack(5) == 9 }\n"] {
        let accepted = module(&format!("{forwarded}{suffix}"));
        assert_eq!(accepted.summary(), NONE, "{}", accepted.report);
    }
    let rejected = module(&format!("{forwarded}test invoke {{ by_pack(\"s\") }}\n"));
    assert_eq!(
        rejected.summary(),
        ["m.hgl:19:15 type/type.mismatch EXPR-7"],
        "{}",
        rejected.report
    );
    assert!(rejected.report.contains("`relay<[list<i64, 2>]>`"));

    // GEN-7b, GEN-19: every admitted U must support extra[0].
    let indexed = format!(
        "{definitions}\
         const fn with_index<T, U>(value: T, extra: U) -> i64 requires U == list<i64> {{\n\
             let unused = extra[0]\n\
             let items = items_of(value)\n\
             return first(items)\n\
         }}\n"
    );
    let accepted = module(&format!(
        "{indexed}test invoke {{ assert with_index(5, [0]) == 9 }}\n"
    ));
    assert_eq!(accepted.summary(), NONE, "{}", accepted.report);
    let rejected = module(&format!(
        "{indexed}test invoke {{ with_index(\"s\", [0]) }}\n"
    ));
    assert_eq!(
        rejected.summary(),
        ["m.hgl:19:15 type/type.mismatch EXPR-7"],
        "{}",
        rejected.report
    );

    let node = format!(
        "{definitions}\
         fn with_endpoint<T, U>(value: T, extra: U) -> i64 requires U == tuple<i64, i64> {{\n\
             when all_valid(extra) {{\n\
                 let read = extra\n\
                 let items = items_of(value)\n\
                 return first(items)\n\
             }}\n\
         }}\n"
    );
    let entry = |value_type| {
        module(&format!(
            "{node}fn entry(value: {value_type}, extra: tuple<i64, i64>) -> i64 => with_endpoint(value, extra)\n"
        ))
    };
    let accepted = entry("i64");
    assert_eq!(accepted.summary(), NONE, "{}", accepted.report);
    let rejected = entry("str");
    assert_eq!(rejected.findings.len(), 1, "{}", rejected.report);
    assert_eq!(rejected.findings[0].rule, "EXPR-7", "{}", rejected.report);
    assert!(rejected.report.contains("`first<list<i64, 2>>`"));
    assert!(
        rejected
            .report
            .contains("`with_endpoint<str, tuple<i64, i64>>`")
    );
}

/// GEN-7 and FN-19: the final body supplies types through captures,
/// iteration bindings and a call that consumes a forwarded pack's result.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn a_reread_follows_the_types_it_gives_to_consumers() {
    for route in [
        concat!(
            "const fn apply<T>(f: const fn(T) -> i64, input: T) -> i64 => f(input)\n",
            "const fn visit<T>(value: T) -> i64 {\n",
            "    let items = items_of(value)\n",
            "    return apply(fn(input) => first(items), value)\n",
            "}\n",
        ),
        concat!(
            "operator rows_of<T, C>(value: T) -> C\n",
            "impl const fn rows_of<T>(value: T) -> list<list<i64, 2>, 1> => [[1, 2]]\n",
            "impl const fn rows_of(value: i64) -> list<list<i64, 3>, 1> => [[value, value, value]]\n",
            "const fn visit<T>(value: T) -> i64 {\n",
            "    var total = 0\n",
            "    for row in rows_of(value) { total = total + first(row) }\n",
            "    return total\n",
            "}\n",
        ),
        "const fn visit<...A>(input: ...A) -> i64 => first(items_of(...input))\n",
    ] {
        let accepted = module(&format!(
            "{PROVISIONAL_RESULTS}{route}test invoke {{ assert visit(5) == 9 }}\n"
        ));
        assert_eq!(accepted.summary(), NONE, "{}", accepted.report);
        let rejected = module(&format!(
            "{PROVISIONAL_RESULTS}{route}test invoke {{ visit(\"s\") }}\n"
        ));
        assert_eq!(rejected.findings.len(), 1, "{}", rejected.report);
        assert_eq!(rejected.findings[0].rule, "EXPR-7", "{}", rejected.report);
        assert!(rejected.report.contains("`first<list<i64, 2>>`"));
    }
}

/// GEN-7: a callback's parameter is typed by the final call. This works
/// for an ordinary call and where the input comes from FN-19 forwarding.
#[test]
fn a_callback_parameter_uses_the_type_selected_in_its_instance() {
    let apply = "const fn apply<T>(f: const fn(T) -> i64, input: T) -> i64 => f(input)\n";
    for route in [
        "const fn visit<T>(value: T) -> i64 => apply(fn(input) => first(input), items_of(value))\n",
        "const fn visit<...A>(values: ...A) -> i64 => apply(fn(input) => first(input), items_of(...values))\n",
    ] {
        let call = "test invoke { assert visit(5) == 9 }\n";
        let accepted = module(&format!("{PROVISIONAL_RESULTS}{apply}{route}{call}"));
        assert_eq!(accepted.summary(), NONE, "{}", accepted.report);

        let definitions = PROVISIONAL_RESULTS
            .replace("marker(value: list<i64, 2>)", "marker(value: list<i64, 3>)");
        let rejected = module(&format!("{definitions}{apply}{route}{call}"));
        assert_eq!(
            rejected.summary(),
            ["m.hgl:11:22 type/type.mismatch EXPR-7"],
            "{}",
            rejected.report
        );
        assert!(rejected.report.contains("`first<list<i64, 3>>`"));
    }
}

/// GEN-7: non-generic bodies make instances where they write the calls or
/// references. Calling those bodies does not make those instances again.
#[test]
fn forwarding_through_a_non_generic_body_reports_only_its_making_site() {
    let checked = module(concat!(
        "operator fetch<T, R>(value: T) -> R\n",
        "impl const fn fetch<T>(value: T) -> i64 => 5\n",
        "impl const fn fetch(value: i64) -> str => \"other\"\n",
        "const fn inferred<T>(value: T) -> i64 {\n",
        "    let answer = fetch(value)\n",
        "    return answer\n",
        "}\n",
        "const fn relay<...A>(values: ...A) -> i64 => inferred(...values)\n",
        "const fn via<T>(value: T) -> i64 => relay(value)\n",
        "const fn apply(f: const fn(i64) -> i64, value: i64) -> i64 => f(value)\n",
        "const fn reference(value: i64) -> i64 => apply(via<i64>, value)\n",
        "const fn named(value: i64) -> i64 => relay(value)\n",
        "test invoke { reference(3)\n reference(4)\n named(5) }\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:12:48 type/type.mismatch EXPR-5",
            "m.hgl:13:38 type/type.mismatch EXPR-5",
        ],
        "{}",
        checked.report
    );
}

/// GEN-7, ERR-9: the type error in this instance precedes the recursive
/// call's admission and confines the error to the making site. The recursive
/// call's own `list<T>` is not a type that the `requires` admits, which the
/// declaration reports once.
#[test]
fn an_ill_typed_indexed_instance_does_not_make_a_recursive_call() {
    let checked = module(concat!(
        "const fn repeat<T>(items: T, n: i64) -> i64 requires T in {list<i64>} {\n",
        "    if n <= 0 { return 0 }\n",
        "    return repeat([items, items[0]], n - 1)\n",
        "}\n",
        "test invoke { assert repeat([7], 3) == 0 }\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:4:12 constraint/requires.unmet GEN-7",
            "m.hgl:6:22 type/type.mismatch EXPR-5",
        ],
        "{}",
        checked.report
    );
}

/// GEN-7: an unrelated changed result does not move a call's rejection.
#[test]
fn a_changed_result_does_not_relocate_other_argument_checks() {
    for (mode, expected) in [
        ("var", "name/binding.immutable FN-15"),
        ("const", "type/argument.constant FN-1"),
    ] {
        let checked = module(&format!(
            concat!(
                "operator fetch<T, R>(value: T) -> R\n",
                "impl const fn fetch<T>(value: T) -> i64 => 5\n",
                "impl const fn fetch(value: i64) -> str => \"other\"\n",
                "operator update<T>(value: T) -> i64\n",
                "impl const fn update<T>(value: T) -> i64 => 1\n",
                "impl const fn update({mode} value: i64) -> i64 => value\n",
                "const fn both<T>(value: T) -> i64 {{\n",
                "    let answer = fetch(value)\n",
                "    return update(value)\n",
                "}}\n",
                "test invoke {{ both(3) }}\n",
            ),
            mode = mode,
        ));
        assert_eq!(checked.summary(), [format!("m.hgl:12:15 {expected}")]);
        let lines: Vec<_> = checked.report.lines().collect();
        let at = lines
            .iter()
            .position(|line| line.contains("the instance's body rejects here"))
            .unwrap();
        assert!(
            lines[at - 1].contains("return update(value)"),
            "{}",
            checked.report
        );
    }
}

/// GEN-7: a failing use of an inferred binding points through an alias
/// to its initializer when another call also changed its result type.
#[test]
fn an_instance_reports_the_changed_call_that_its_local_reads() {
    let checked = module(concat!(
        "operator fetch<T, R>(value: T) -> R\n",
        "impl const fn fetch<T>(value: T) -> i64 => 5\n",
        "impl const fn fetch(value: i64) -> str => \"other\"\n",
        "operator items_of<T, R>(value: T) -> R\n",
        "impl const fn items_of<T>(value: T) -> list<i64, 2> => [1, 2]\n",
        "impl const fn items_of(value: i64) -> list<i64, 3> => [1, 2, 3]\n",
        "const fn two<T>(value: T) -> i64 {\n",
        "    let answer = fetch(value)\n",
        "    let alias = answer\n",
        "    let items = items_of(value)\n",
        "    return alias\n",
        "}\n",
        "test invoke { two(1) }\n",
    ));
    assert_eq!(checked.summary(), ["m.hgl:14:15 type/type.mismatch EXPR-5"]);
    assert!(checked.report.contains("two<i64>"), "{}", checked.report);
    assert!(
        !checked
            .report
            .contains("this call selected a different result type"),
        "{}",
        checked.report
    );
}

/// GEN-7: the inferred type of a mutable local originates at its initializer.
#[test]
fn a_changed_result_keeps_the_label_on_a_var_initializer() {
    let checked = module(concat!(
        "operator fetch<T, R>(value: T) -> R\n",
        "impl const fn fetch<T>(value: T) -> i64 => 5\n",
        "impl const fn fetch(value: i64) -> str => \"other\"\n",
        "const fn read<T>(value: T) -> i64 {\n",
        "    var answer = fetch(value)\n",
        "    return answer\n",
        "}\n",
        "test invoke { read(3) }\n",
    ));
    assert_eq!(checked.summary(), ["m.hgl:9:15 type/type.mismatch EXPR-5"]);
    let lines: Vec<_> = checked.report.lines().collect();
    let label = lines
        .iter()
        .position(|line| line.contains("the instance's body rejects here"))
        .unwrap();
    assert!(lines[label - 1].contains("var answer = fetch(value)"));
}

/// GEN-2: a call resolves each generic parameter of its callee, and
/// the instance has what each stands for in place: in the signature, in
/// the locals, and in each expression's type. GEN-16: an operation the
/// declaration requires is the call of the candidate that answers the
/// requirement at that call.
#[test]
fn an_instance_has_the_calls_types_and_candidates() {
    let checked = module(concat!(
        "const fn sum<T>(a: T, b: T) -> T requires add_(T, T) -> T {\n",
        "    let both = add_(a, b)\n",
        "    return both\n",
        "}\n",
        "const fn floats() -> f64 => sum(1.5, 2.5)\n",
        "const fn texts() -> str => sum(\"a\", \"b\")\n",
    ));
    assert_eq!(checked.summary(), NONE);
    // As it is declared, the body requires and selects nothing.
    assert_eq!(called(&checked, body(&checked, "sum")), NONE);

    let (taken, instance) = first_instance(&checked, "floats");
    assert_eq!(signature(&taken), "(a: f64, b: f64) -> f64");
    assert!(taken.generics.is_empty());
    let locals: Vec<String> = instance
        .locals
        .iter()
        .map(|local| format!("{}: {}", local.name, local.ty))
        .collect();
    assert_eq!(locals, ["a: f64", "b: f64", "both: f64"]);
    assert_eq!(called(&checked, &instance), ["add_(f64, f64)"]);

    let (taken, instance) = first_instance(&checked, "texts");
    assert_eq!(signature(&taken), "(a: str, b: str) -> str");
    assert_eq!(called(&checked, &instance), ["add_(str, str)"]);
}

#[test]
fn a_required_call_reads_configuration_as_its_selected_parameter() {
    // GEN-16, EXPR-5, ERR-5: the selected candidate reads the result's
    // value, and its failure is returned by the function doing the read.
    let checked = module(
        "operator choose<T, F>{fallback: F = 0}(value: T) -> i64
impl const fn choose{fallback: i64}(value: bool) -> i64 => fallback
const fn forward<T>(value: T, fallback: result<i64, error>) -> result<i64, error> requires choose(T) -> i64 {
    return ok(choose{fallback: fallback}(value))
}
const fn use_it(fallback: result<i64, error>) -> result<i64, error> => forward(false, fallback)",
    );
    assert_eq!(checked.judged(), NONE, "{}", checked.report);
    let (_, instance) = first_instance(&checked, "use_it");
    let mut found = false;
    walk_statements(&instance.statements, &mut |value| {
        let ExprKind::Call {
            callee: Callee::Candidate { .. },
            arguments,
            ..
        } = &value.kind
        else {
            return;
        };
        let configuration = arguments
            .iter()
            .find(|argument| argument.parameter == Some(0));
        assert!(matches!(
            configuration.map(|argument| &argument.value.kind),
            Some(ExprKind::Raised {
                raise: Raise::Return,
                ..
            })
        ));
        found = true;
    });
    assert!(found);
}

/// GEN-7: a call in a generic body is answered by what that body's
/// declaration states. In the body's instance it has the candidate
/// that answers there, and the types of that instance: so the instance
/// it asks for in turn is whole.
#[test]
fn a_call_in_an_instance_asks_for_a_whole_instance() {
    let checked = module(concat!(
        "operator fuse<L, R, O>(lhs: L, rhs: R) -> O\n",
        "impl const fn fuse(lhs: i64, rhs: i64) -> i64 => lhs\n",
        "const fn twice<T>(value: T) -> T requires fuse(T, T) -> T => fuse(value, value)\n",
        "const fn outer<U>(value: U) -> list<U> requires fuse(U, U) -> U => [twice(value)]\n",
        "const fn top() -> list<i64> => outer(2)\n",
    ));
    assert_eq!(checked.judged(), NONE);
    let (taken, outer) = first_instance(&checked, "top");
    assert_eq!(signature(&taken), "(value: i64) -> list<i64>");
    assert_eq!(called(&checked, &outer), ["twice(T) <i64>"]);
    // The call of `twice` in that instance: its own instance.
    let (module, declaration, generics, requirements) = calls(&outer).remove(0);
    let (taken, twice) = crate::common::instance(
        &checked.program,
        (module, declaration),
        &generics,
        &requirements,
        hgl_analyser::InstanceInputs::default(),
    )
    .expect("`twice` has a body");
    assert_eq!(signature(&taken), "(value: i64) -> i64");
    assert_eq!(called(&checked, &twice), ["fuse(i64, i64)"]);
}

/// GEN-7: "In the instance the call is of the type its selected
/// candidate gives." A requirement with no result arrow, `pick(T)`,
/// leaves its call's type open in the generic body; the instance's
/// local is of the selected candidate's `i64` (#615, #939).
#[test]
fn a_required_call_is_of_its_selected_candidate_s_result() {
    let checked = module(concat!(
        "operator pick<T, O>(value: T) -> O\n",
        "impl const fn pick(value: i64) -> i64 => value\n",
        "const fn wrapper<T>(value: T) -> bool requires pick(T) {\n",
        "    let ignored = pick(value)\n",
        "    return true\n",
        "}\n",
        "const fn top() -> bool => wrapper(1)\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    let (taken, wrapper) = first_instance(&checked, "top");
    assert_eq!(signature(&taken), "(value: i64) -> bool");
    assert_eq!(called(&checked, &wrapper), ["pick(i64)"]);
    let ignored: Vec<String> = wrapper
        .locals
        .iter()
        .filter(|local| local.name == "ignored")
        .map(|local| local.ty.to_string())
        .collect();
    assert_eq!(ignored, ["i64"]);
}

/// GEN-7: what the body does with a required call's result is checked
/// in each instance with the selected candidate's result. `got + got`
/// gives a `str` in `twice<bool>`, which `-> i64` does not take: the
/// call that makes that instance rejects, with the code the body
/// written out would have. `twice<i64>` holds.
#[test]
fn a_required_call_s_selected_result_is_checked_in_the_instance() {
    let checked = module(concat!(
        "operator pick<T, O>(value: T) -> O\n",
        "impl const fn pick(value: i64) -> i64 => value\n",
        "impl const fn pick(value: bool) -> str => \"b\"\n",
        "const fn twice<T>(value: T) -> i64 requires pick(T) {\n",
        "    let got = pick(value)\n",
        "    return got + got\n",
        "}\n",
        "const fn good() -> i64 => twice(4)\n",
        "const fn bad() -> i64 => twice(true)\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:10:26 operator/operator.no_candidate OPS-1"],
        "{}",
        checked.report
    );
    assert!(
        checked.report.contains("GEN-7: in `twice<bool>`"),
        "{}",
        checked.report
    );
}

/// GEN-13: a generic value parameter is a compile-time constant, and
/// read as a value in an instance it is the constant the call gives:
/// an integer, a duration, and a member of an enum (TYPE-7). One given
/// to a callee's generic value parameter is that constant there too.
#[test]
fn a_generic_value_is_the_constant_the_call_gives() {
    let checked = module(concat!(
        "enum Side { buy, sell }\n",
        "const fn width<const N: i64>() -> i64 => N\n",
        "const fn wait<const D: duration>() -> duration => D\n",
        // An option of a candidate: the call says which member it is.
        "operator choose(value: i64) -> Side\n",
        "impl const fn choose<const S: Side = .buy>(value: i64) -> Side => S\n",
        "const fn again<const M: i64>() -> i64 => width<M>()\n",
        "const fn three() -> i64 => width<3>()\n",
        "const fn second() -> duration => wait<1s>()\n",
        "const fn selling() -> Side => choose(1, S: Side.sell)\n",
        "const fn buying() -> Side => choose(1)\n",
        "const fn four() -> i64 => again<4>()\n",
    ));
    assert_eq!(checked.summary(), NONE);
    let returned = |name: &str| -> ExprKind {
        let (_, instance) = first_instance(&checked, name);
        let Some(hgl_analyser::hir::Stmt::Return {
            value: Some(value), ..
        }) = instance.statements.first()
        else {
            panic!("a return with a value");
        };
        value.kind.clone()
    };
    assert_eq!(returned("three"), ExprKind::Literal(Value::Int(3)));
    assert_eq!(
        returned("second"),
        ExprKind::Literal(Value::Duration(1_000_000))
    );
    assert!(
        matches!(returned("selling"), ExprKind::EnumMember { member: 1, .. }),
        "{:?}",
        returned("selling")
    );
    // The option's default, where the call gives none.
    assert!(
        matches!(returned("buying"), ExprKind::EnumMember { member: 0, .. }),
        "{:?}",
        returned("buying")
    );
    // `width<M>()` in the instance of `again<4>` is `width<4>()`.
    let (_, again) = first_instance(&checked, "four");
    assert_eq!(called(&checked, &again), ["width() <4>"]);
}

/// The body of the instance that the first call of `body` asks for.
fn first_called(checked: &Checked, body: &Body) -> Body {
    let (module, declaration, generics, requirements) = calls(body).remove(0);
    crate::common::instance(
        &checked.program,
        (module, declaration),
        &generics,
        &requirements,
        hgl_analyser::InstanceInputs::default(),
    )
    .expect("the called function has a body")
    .1
}

/// GEN-16, core's OPS-9: a graph that states `add_(T, T) -> T` answers
/// the requirement of the temporal candidate it calls. The instance of
/// the graph for a list calls that candidate for the list, with the
/// program's `add_` for its requirement; and what the candidate's own
/// instance calls, through core's private functions, calls it.
#[test]
fn a_graphs_instance_reaches_the_value_candidate() {
    let checked = module(concat!(
        "impl const fn add_(lhs: list<f64>, rhs: list<f64>) -> list<f64> => lhs\n",
        "fn identity_sum<T>(lhs: T, rhs: T) -> T\n",
        "    requires add_(T, T) -> T => lhs +{invalid: .identity} rhs\n",
        "fn wired(a: list<f64>, b: list<f64>) -> list<f64> => identity_sum(a, b)\n",
    ));
    assert_eq!(checked.judged(), NONE);
    let (_, graph) = first_instance(&checked, "wired");
    assert_eq!(
        called(&checked, &graph),
        ["add_(T, T) <list<f64>, .identity>"]
    );
    // Core's graph for a pair gives it to a node, which gives two values that
    // are there to the operation of a type that holds no null.
    let mut body = graph;
    for expected in [
        ["sum_of_present(list<T>, list<T>) <f64>"],
        ["sum_of_valid(T, T) <list<f64>>"],
        ["sum_unless_null(T, T) <list<f64>>"],
        ["add_(list<f64>, list<f64>)"],
    ] {
        body = first_called(&checked, &body);
        assert_eq!(called(&checked, &body), expected);
    }
}

/// TYPE-9 and core's OPS-9: `atomic<f64>` normalizes to `f64`, so a pair
/// of an `f64` takes core's candidate for an `atomic<T>` whose type a
/// literal may take. It calls a node, which reaches `add_(f64, f64)`
/// through core's `sum_unless_null`.
#[test]
fn a_scalar_pair_takes_the_atomic_candidate() {
    let checked = module(concat!(
        "fn identity_sum<T>(lhs: T, rhs: T) -> T\n",
        "    requires add_(T, T) -> T => lhs +{invalid: .identity} rhs\n",
        "fn wired(a: f64, b: f64) -> f64 => identity_sum(a, b)\n",
    ));
    assert_eq!(checked.judged(), NONE);
    let (taken, graph) = first_instance(&checked, "wired");
    assert_eq!(signature(&taken), "(lhs: f64, rhs: f64) -> f64");
    assert_eq!(
        called(&checked, &graph),
        ["add_(atomic<T>, atomic<T>) <f64, .identity>"]
    );
    let candidate = first_called(&checked, &graph);
    assert_eq!(
        called(&checked, &candidate),
        ["sum_of_atomic(atomic<L>, atomic<R>) <f64, f64, f64>"]
    );
    let node = first_called(&checked, &candidate);
    assert_eq!(
        called(&checked, &node),
        [
            "sum_unless_null(T, T) <f64>",
            "same_operand(T) <f64>",
            "same_operand(T) <f64>",
            "same_operand(T) <f64>",
            "same_operand(T) <f64>",
        ]
    );
    let sum = first_called(&checked, &node);
    assert_eq!(called(&checked, &sum), ["add_(f64, f64)"]);
}

/// GEN-5: an unwritten callback result can select the candidate that keeps it.
#[test]
fn anonymous_callback_bodies_select_the_result_candidate() {
    let checked = module(
        r#"
fn record(value: i64) { when {} }

operator visit<R>(f: fn(i64) -> R, value: i64) -> R
impl fn visit<R>(f: fn(i64) -> R, value: i64) -> R => f(value)
impl fn visit(f: fn(i64), value: i64) => f(value)

operator concrete<R>(f: fn(i64) -> R, value: i64) -> R
impl fn concrete(f: fn(i64) -> i64, value: i64) -> i64 => f(value)
impl fn concrete(f: fn(i64), value: i64) => f(value)

operator discard(f: fn(i64), value: i64)
impl fn discard(f: fn(i64), value: i64) => f(value)

fn keep(value: i64) -> i64 => capture(visit, fn(x) => x + 1, value).value
fn grouped(value: i64) -> i64 => capture(visit, (fn(x) => x + 1), value).value
fn fixed(value: i64) -> i64 => capture(concrete, fn(x) => x + 1, value).value
fn written(value: i64) -> i64 => capture(visit, fn(x) -> i64 => x + 1, value).value
fn effects(value: i64) {
    visit(fn(x) => record(x), value)
    discard(fn(x) => x + 1, value)
}
"#,
    );
    // FN-7, ERR-10: only discard drops the callback's pure result.
    assert_eq!(
        checked.summary(),
        ["m.hgl:22:22 warning/statement.no_effect ERR-10"],
        "{}",
        checked.report
    );
}

/// GEN-5: keeping the callback result takes precedence over the
/// other candidate's concrete callback input.
#[test]
fn a_retained_result_outranks_a_concrete_callback_input() {
    let checked = module(
        r#"
operator visit<T, R>(f: fn(T) -> R, value: T) -> R
impl fn visit<T, R>(f: fn(T) -> R, value: T) -> R => f(value)
impl fn visit(f: fn(i64), value: i64) => f(value)

fn call(value: i64) { visit(fn(x) => x + 1, value) }
"#,
    );
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    assert_eq!(
        called(&checked, body(&checked, "call")),
        ["visit(fn(T) -> R, T) <i64, i64>"]
    );
}

/// GEN-5: keeping the callback result takes precedence over the
/// other candidate's concrete ordinary argument.
#[test]
fn a_retained_result_outranks_a_concrete_ordinary_parameter() {
    let checked = module(
        r#"
operator visit<T, R>(f: fn(i64) -> R, value: T) -> R
impl fn visit<T, R>(f: fn(i64) -> R, value: T) -> R => f(1)
impl fn visit(f: fn(i64), value: i64) => f(value)

fn call(value: i64) { visit(fn(x) => x + 1, value) }
"#,
    );
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    assert_eq!(
        called(&checked, body(&checked, "call")),
        ["visit(fn(i64) -> R, T) <i64, i64>"]
    );
}

/// GEN-1: a call of an instance whose result is absent is a statement.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn resultless_calls_reject_in_value_positions() {
    let definitions = concat!(
        "fn record(value: i64) {}\n",
        "fn through<R>(f: fn(i64) -> R, value: i64) -> R => f(value)\n",
        "fn accept<T>(value: T) {}\n",
        "fn accept_nullable(value: i64?) {}\n",
    );
    for (definition, rule, detail) in [
        (
            "fn call(value: i64) { let unused = (through(record, value)) }",
            "GEN-1",
            "this call gives no result",
        ),
        (
            "fn call(value: i64) => accept(through(record, value))",
            "GEN-1",
            "this call gives no result",
        ),
        (
            "fn call(value: i64) -> i64 { return through(record, value) }",
            "FN-17",
            "the parameter takes `fn(i64) -> i64`",
        ),
        (
            "fn call(value: i64) { if through(record, value) { record(value) } }",
            "FN-17",
            "the parameter takes `fn(i64) -> bool`",
        ),
        (
            "fn call(value: i64) -> i64? => through(record, value)",
            "GEN-1",
            "this call gives no result",
        ),
        (
            "fn call(value: i64) => accept_nullable(through(record, value))",
            "GEN-1",
            "this call gives no result",
        ),
        (
            "fn call(value: i64) { let unused: i64? = through(record, value) }",
            "GEN-1",
            "this call gives no result",
        ),
        (
            "fn call(value: i64) { let unused = record(value) }",
            "FN-7",
            "this call gives no result",
        ),
    ] {
        let checked = module(&format!("{definitions}{definition}\n"));
        assert_eq!(checked.findings.len(), 1, "{}", checked.report);
        assert_eq!(checked.findings[0].code, "type/type.mismatch");
        assert_eq!(checked.findings[0].rule, rule, "{}", checked.report);
        assert!(checked.report.contains(detail), "{}", checked.report);
    }
    let checked = module(&format!(
        "{definitions}fn call(value: i64) => through(fn(input) => {{ (record(input)) }}, value)\n"
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// GEN-1 and GEN-7: a resultless binding does not supply a type in a body.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn written_types_in_a_body_cannot_use_a_resultless_binding() {
    let definitions = concat!(
        "fn record(value: i64) {}\n",
        "fn keep<T>(value: T) -> T => value\n",
        "struct Box<T> { value: T? }\n",
    );
    for statement in [
        "let unused = keep<R?>(null)",
        "var unused: Box<R>",
        "let unused: list<R> = []",
        "let unused = Box<R>(value: null)",
    ] {
        let checked = module(&format!(
            "{definitions}fn through<R>(f: fn(i64) -> R, value: i64) -> R {{\n                 {statement}\n    f(value)\n}}\nfn call(value: i64) => through(record, value)\n"
        ));
        assert_eq!(checked.findings.len(), 1, "{}", checked.report);
        assert_eq!(checked.findings[0].code, "type/type.mismatch");
        assert_eq!(checked.findings[0].rule, "GEN-1", "{}", checked.report);
        assert!(
            checked.report.contains("this requires a type")
                && checked.report.contains("through<none>"),
            "{}",
            checked.report,
        );
    }
}

/// GEN-7, ERR-9: a failed declaration needs no second instance report.
#[test]
fn a_rejected_declaration_does_not_report_resultless_instance_errors() {
    let checked = module(concat!(
        "fn record(value: i64) {}\n",
        "fn increment(value: i64) -> i64 => value + 1\n",
        "fn through<R>(f: fn(i64) -> R, value: i64) -> R => increment(f(value))\n",
        "fn first(value: i64) => through(record, value)\n",
        "fn second(value: i64) => through(record, value)\n",
    ));
    assert_eq!(checked.findings.len(), 2, "{}", checked.report);
    for finding in &checked.findings {
        assert_eq!(finding.code, "type/type.mismatch");
        assert!(finding.at.starts_with("m.hgl:4:"), "{}", checked.report);
    }
}

/// GEN-7: an explicit return stays a return in an instance with no result.
#[test]
fn returning_a_resultless_callback_rejects_at_the_call() {
    let checked = module(concat!(
        "fn record(value: i64) {}\n",
        "fn through<R>(f: fn(i64) -> R, value: i64) -> R { return f(value) }\n",
        "fn call(value: i64) => through(record, value)\n",
    ));
    assert_eq!(checked.findings.len(), 1, "{}", checked.report);
    assert_eq!(checked.findings[0].code, "type/type.mismatch");
    assert_eq!(checked.findings[0].at, "m.hgl:4:24");
    assert!(
        checked
            .report
            .contains("this call makes the instance `through<none>`")
    );
}

/// GEN-1 and FN-17: an absence can only bind a complete result slot.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn resultless_callbacks_respect_all_uses_of_the_result_type() {
    let definitions = "fn record(value: i64) {}\n";
    for signature in [
        "fn use_it<R>(f: fn(i64) -> R, value: i64) -> list<R> => [f(value)]",
        "fn use_it<R>(f: fn(i64) -> R, value: R) -> R => value",
        "fn use_it<R>(f: fn(i64) -> R, value: i64) -> ref R { when {} }",
        "fn use_it<R>(f: fn(i64) -> R, value: i64) -> R requires R in {i64} => f(value)",
    ] {
        let checked = module(&format!(
            "{definitions}{signature}\nfn call(value: i64) => use_it(record, value)\n"
        ));
        assert_eq!(checked.findings.len(), 1, "{}", checked.report);
        assert_eq!(
            checked.findings[0].code, "type/type.mismatch",
            "{}",
            checked.report
        );
    }
    let checked = module(concat!(
        "const fn each_of(f: const fn(i64), value: i64) => f(value)\n",
        "const fn add_one(value: i64) -> i64 => value + 1\n",
        "const fn call() => each_of(add_one, 2)\n",
    ));
    assert_eq!(checked.findings.len(), 1, "{}", checked.report);
    assert_eq!(checked.findings[0].code, "type/type.mismatch");
}

/// GEN-1 and FN-17: a result bound to a type parameter requires a result.
#[test]
fn a_bound_result_parameter_rejects_a_resultless_callback() {
    let definitions = concat!(
        "fn record(value: i64) {}\n",
        "fn through<R>(f: fn(i64) -> R, value: i64) -> R => f(value)\n",
    );
    for (result_type, body) in [
        ("T", "let got: T = through<T>(record, value)\n    got"),
        ("T", "through<T>(record, value)\n    seed"),
        ("i64", "let got: i64 = through<i64>(record, value)\n    got"),
    ] {
        let checked = module(&format!(
            "{definitions}fn outer<T>(seed: T, value: i64) -> {result_type} {{\n    {body}\n}}\n\
             fn caller(value: i64) -> i64 => outer(1, value)\n"
        ));
        assert_eq!(checked.findings.len(), 1, "{}", checked.report);
        assert_eq!(checked.findings[0].code, "type/type.mismatch");
        assert_eq!(checked.findings[0].rule, "FN-17");
        assert!(
            checked
                .report
                .contains(&format!("the parameter takes `fn(i64) -> {result_type}`"))
        );
    }
}

/// GEN-2: dropping the call's value does not resolve the generic.
#[test]
fn discarding_a_call_does_not_bind_a_result_parameter_to_none() {
    let checked = module("fn make<T>() -> T { when {} }\nfn call() => make()\n");
    assert_eq!(checked.findings.len(), 1, "{}", checked.report);
    assert_eq!(checked.findings[0].code, "type/generic.unresolved");
}

/// CTRL-16 admits module constants and generic value parameters as keys.
#[test]
fn ordinary_parameters_are_not_pack_membership_keys() {
    for modifier in ["", "const "] {
        let checked = module(&format!(
            "const fn pick<...Ps>({modifier}key: i64, items: ...Ps) -> i64 =>
    if key in arg_keys(Ps) {{ 1 }} else {{ 2 }}"
        ));
        assert_eq!(checked.findings.len(), 1, "{}", checked.report);
        assert_eq!(checked.findings[0].code, "type/type.mismatch");
        assert_eq!(checked.findings[0].rule, "CTRL-16");
    }
}

/// CTRL-16: only values can supply keys, even for an unused declaration.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn type_parameters_and_pack_objects_are_not_pack_membership_keys() {
    for (generics, key, call) in [
        ("<T, ...Ps>", "T", "pick<i64>(7)"),
        ("<...Ps>", "Ps", "pick(7)"),
        ("<...Ps>", "items", "pick(7)"),
    ] {
        let membership = format!("{key} in arg_keys(Ps)");
        let conditional = format!("if {membership} {{ true }} else {{ false }}");
        for (body, column) in [(&conditional, 8), (&membership, 5)] {
            for used in [
                String::new(),
                format!("\nconst fn invoke() -> bool => {call}"),
            ] {
                let checked = module(&format!(
                    "const fn pick{generics}(items: ...Ps) -> bool =>\n    {body}{used}"
                ));
                assert_eq!(checked.findings.len(), 1, "{}", checked.report);
                let finding = &checked.findings[0];
                assert_eq!(finding.code, "type/type.mismatch", "{}", checked.report);
                assert_eq!(finding.rule, "CTRL-16", "{}", checked.report);
                assert_eq!(
                    finding.at,
                    format!("m.hgl:3:{column}"),
                    "{}",
                    checked.report
                );
            }
        }
    }
}

/// Only an instance that selects the branch reports its errors (CTRL-16).
#[test]
fn a_chosen_pack_branch_reports_its_own_error_at_the_making_call() {
    for (other, code) in [
        (r#""wrong""#, "type/type.mismatch"),
        ("not_bound()", "name/name.unknown"),
        ("hold<Ps[Key]>(4)", "type/pack.name"),
    ] {
        let checked = module(&format!(
            "const Key: i64 = 0
const fn hold<T>(value: T) -> T => value
const fn pick<...Ps>(items: ...Ps) -> i64 =>
    if Key in arg_keys(Ps) {{ items[Key] }} else {{ {other} }}
const fn good() -> i64 => pick(7)
const fn bad() -> i64 => pick()",
        ));
        assert_eq!(checked.findings.len(), 1, "{}", checked.report);
        assert_eq!(checked.findings[0].code, code);
        assert_eq!(checked.findings[0].at, "m.hgl:7:26", "{}", checked.report);
    }
}

/// A direct anonymous call checks its chosen pack arm at the making call (FN-7, CTRL-16).
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn direct_anonymous_calls_recheck_the_chosen_pack_arm() {
    let branch = r#"if Key in arg_keys(Ps) { "wrong" } else { 0 }"#;
    let direct = format!("(fn() -> i64 => {branch})()");
    let nested = format!("(fn() -> i64 => {direct})()");
    for body in [direct, nested] {
        let source = format!(
            "const Key: i64 = 0
const fn pick<...Ps>(items: ...Ps) -> i64 =>
    {body}
const fn skips() -> i64 => pick()"
        );
        let skipped = module(&source);
        assert!(skipped.findings.is_empty(), "{}", skipped.report);

        let selected = module(&format!("{source}\nconst fn selects() -> i64 => pick(7)"));
        assert_eq!(selected.findings.len(), 1, "{}", selected.report);
        assert_eq!(
            selected.findings[0].code, "type/type.mismatch",
            "{}",
            selected.report
        );
        assert_eq!(selected.findings[0].at, "m.hgl:6:30", "{}", selected.report);
    }
}

/// A callback role trial leaves a selected arm's written pack lookup checked (FN-4, CTRL-16).
#[test]
fn callback_role_trials_keep_selected_pack_member_errors() {
    let checked = module(
        "const First: i64 = 0
const Second: i64 = 1
const fn ident<T>(value: T) -> T => value
const fn calculate(input: i64) -> i64 => input + 2
fn calculate(input: str) -> i64 => 17
fn project<...Ps>(read: const fn(i64) -> i64, tick: i64, items: ...Ps) -> i64 {
    let score = calculate(read(1))
    if First in arg_keys(Ps) {
        return tick + score + ident<Ps[Second]>(7)
    } else { return tick + score }
}
fn relay(read: const fn(i64) -> i64, tick: i64) -> i64 => project(read, tick, tick + 1)",
    );
    assert_eq!(checked.findings.len(), 1, "{}", checked.report);
    assert_eq!(
        checked.findings[0].code, "type/pack.name",
        "{}",
        checked.report
    );
    assert_eq!(checked.findings[0].at, "m.hgl:13:59", "{}", checked.report);
}

/// Deferring a membership test does not establish a later assignment
/// in an instance whose selected branch has no assignment (CTRL-11/16).
#[test]
fn a_pack_branch_must_assign_where_the_instance_reads_the_binding() {
    let checked = module(
        "const Key: i64 = 0
const fn pick<...Ps>(items: ...Ps) -> i64 {
    var answer: i64
    if Key in arg_keys(Ps) { answer = 7 }
    return answer
}
const fn good() -> i64 => pick(7)
const fn bad() -> i64 => pick()",
    );
    assert_eq!(checked.findings.len(), 1, "{}", checked.report);
    assert_eq!(checked.findings[0].code, "name/binding.unassigned");
    assert_eq!(checked.findings[0].at, "m.hgl:9:26", "{}", checked.report);
}

/// FN-19, CTRL-1: a conditional in a guard does not end the chain.
#[test]
fn a_pack_loop_checks_the_guard_after_a_conditional_guard() {
    let checked = module(concat!(
        "const fn pick(value: i64 = 3) -> i64 => value\n",
        "const fn collect<...Ts>(runtime: bool, items: ...Ts) -> i64 =>\n",
        "    pick(...{for key in arg_keys(Ts): if (if true { true } else { false }) ",
        "{ 1 } else if runtime { items[key] }})\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:4:90 type/type.mismatch FN-19"],
        "{}",
        checked.report
    );
    assert_eq!(checked.findings[0].primary, "runtime");
}

/// FN-19, EXPR-10: the declaration-time runtime-name check follows
/// operands of the guard. An option has its own checks at selection.
#[test]
fn a_pack_loop_guard_does_not_read_options_as_operands() {
    for guard in ["1 =={tol: runtime} 1", "-{k: runtime} 1 == 1"] {
        let checked = module(&format!(
            "const fn pick(value: i64 = 3) -> i64 => value\n\
             const fn collect<...Ts>(runtime: i64, items: ...Ts) -> i64 =>\n\
                 pick(...{{for key in arg_keys(Ts): if {guard} {{ 1 }} }})\n"
        ));
        assert_eq!(checked.summary(), NONE, "{}", checked.report);
    }
}

/// FN-19: a pack's keys are fixed, but its ordinary entries are runtime
/// values and cannot decide which keys a comprehension forwards.
#[test]
fn a_pack_loop_rejects_runtime_entry_conditions() {
    let checked = module(
        r#"const fn one(a: i64 = 7) -> i64 => a
const fn pos(n: i64) -> bool => n > 0
const fn keep<...Ts>(xs: ...{Ts}) -> i64 =>
    one(...{for k in arg_keys(Ts): if xs[k] > 0 { xs[k] }})
const fn called<...Ts>(xs: ...{Ts}) -> i64 =>
    one(...{for k in arg_keys(Ts): if pos(xs[k]) { xs[k] }})
const fn fixed<...Ts>(xs: ...{Ts}) -> i64 =>
    one(...{for k in arg_keys(Ts): if k == "a" { xs[k] }})
const fn used(n: i64) -> i64 => fixed(a: n)
"#,
    );
    let findings: Vec<_> = checked
        .findings
        .iter()
        .map(|finding| (finding.code.as_str(), finding.primary.as_str()))
        .collect();
    assert_eq!(
        findings,
        [
            ("type/type.mismatch", "xs[k] > 0"),
            ("type/type.mismatch", "pos(xs[k])")
        ],
        "{}",
        checked.report
    );
}

/// GEN-8a, GEN-8b: only writable arguments count for admission,
/// even when a missing argument has a default.
#[test]
fn requests_are_judged_by_the_arguments_written() {
    let checked = module(
        r#"const fn fn_op<const a: i64, const b: i64 = 3>(x: i64) -> i64 requires a != b => x + b
instantiate fn_op<3>
const fn packed<T, ...Ts, const n: i64 = 3>(x: T, rest: ...Ts) -> T requires n != 3 => x
instantiate packed<i64, str, bool>
"#,
    );
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    assert!(checked.modules()[0].instantiation_requests.is_empty());
    let checked = module(
        r#"const fn named_first<...Fields, T>(named: ...{Fields}) -> str requires T == str => "s"
const fn named_last<T, ...Fields>(x: T, named: ...{Fields}) -> T requires T == str => x
instantiate named_first<i64>, named_last<i64>
"#,
    );
    let summary = checked.summary();
    assert_eq!(summary.len(), 2, "{}", checked.report);
    assert!(
        summary
            .iter()
            .all(|line| line.ends_with("constraint/requires.unmet GEN-8")),
        "{}",
        checked.report
    );
}

/// GEN-8a, GEN-8b, GEN-2d: an open pack leaves the fixed divisor
/// known. A mixed pack also fixes its length and its written entries.
#[test]
fn open_pack_keeps_the_fixed_bindings_for_defaults() {
    let check = |pack: &str, suffix: &str| {
        let generic = if pack == "Us" { ", ...Us" } else { "" };
        module(&format!(
            r#"operator bad_default<const D: i64, T, ...Ts>(x: T, rest: ...Ts) -> T
impl const fn bad_default<const D: i64, U, const Bad: i64 = 1 // D{generic}>(x: U, rest: ...{pack}) -> U => x
instantiate bad_default<0, str{suffix}>
"#
        ))
    };
    for (pack, suffix) in [
        ("i64{1}", ""),
        ("i64{1}", ", _"),
        ("Us", ""),
        ("Us", ", _"),
        ("i64{2}", ", i64, _"),
        ("i64{2}", ", _, i64"),
    ] {
        let checked = check(pack, suffix);
        assert_eq!(
            checked.summary(),
            ["m.hgl:4:13 type/generic.argument_constant GEN-8"],
            "{pack}{suffix}: {}",
            checked.report
        );
    }
    // GEN-6: an incompatible entry or width excludes this candidate.
    for suffix in [", str, _", ", i64, _, i64"] {
        let checked = check("i64{2}", suffix);
        assert_eq!(checked.summary(), NONE, "{}", checked.report);
    }
}

/// GEN-6g, GEN-13, NUM-12: a concrete candidate takes public-only
/// defaults but needs no standalone generic instance.
#[test]
fn concrete_candidates_check_public_defaults() {
    let checked = module(
        r#"operator fits<T, const b: T = 2>(x: T) -> T
impl const fn fits(x: str) -> str => x
operator initial<T, const N: T = 6 //{zero: .nan} 2>(x: T) -> T
impl const fn initial(x: i64) -> i64 => x
instantiate fits<str>, initial<i64>
instantiate fits<str, "ok">, initial<i64, 3>
"#,
    );
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:6:13 type/type.mismatch GEN-13",
            "m.hgl:6:24 operator/operator.no_candidate OPS-1",
        ],
        "{}",
        checked.report
    );
    assert!(checked.modules()[0].instantiation_requests.is_empty());
}

/// GEN-13, EXPR-6: the written operand still needs a valid comparison
/// when evaluation of the public default skips it.
#[test]
fn a_request_checks_skipped_operators_with_the_written_types() {
    let checked = module(
        r#"operator choose<T, const x: T, const on: bool = true || 1 == x>(v: T) -> bool
impl const fn choose<U, const x: U>(v: U) -> bool => true
instantiate choose<i64, 2>, choose<str, "a", true>
instantiate choose<str, "a">
"#,
    );
    assert_eq!(checked.findings.len(), 1, "{}", checked.report);
    assert_eq!(checked.findings[0].code, "operator/operator.no_candidate");
    assert!(
        checked.findings[0].at.starts_with("m.hgl:5:13"),
        "{}",
        checked.report
    );
}

/// GEN-6g, GEN-8d: a candidate overrides the public default unless
/// the operator needs that default to determine the requested result.
#[test]
fn a_request_checks_the_default_it_takes() {
    let source = r#"operator op<T, const N: T = 6 //{zero: .nan} 2>(x: T) -> T
impl const fn op<T, const N: T = 3>(x: T) -> T => N
instantiate op<i64>
"#;
    let checked = module(source);
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    assert_eq!(
        requested_values(checked.modules()[0]),
        [vec![None, Some(3)]]
    );
    // GEN-8d, EXPR-6: the output uses the comparison either directly
    // or through another default or a GEN-3c equality. Supplying k stops the walk.
    for (public, condition) in [
        ("", ""),
        (", const n: i64 = k", ""),
        (", const n: i64", " requires n == k"),
        (", const n: i64", " requires k == n"),
    ] {
        let candidate = if public.is_empty() {
            ""
        } else {
            ", const n: i64 = 3"
        };
        let size = if public.is_empty() { "k" } else { "n" };
        let checked = module(&format!(
            r#"operator sized<T, const x: T, const k: i64 = if true || 1 == x {{ 2 }} else {{ 3 }}{public}>(v: T) -> list<T, {size}>{condition}
impl const fn sized<T, const x: T, const k: i64 = 3{candidate}>(v: T) -> list<T, {size}> => [for i in 0..<{size}: v]
instantiate sized<str, "a">
instantiate sized<str, "a", 3>
"#
        ));
        assert_eq!(checked.findings.len(), 1, "{}", checked.report);
        assert_eq!(checked.findings[0].code, "operator/operator.no_candidate");
        assert!(
            checked.findings[0].at.starts_with("m.hgl:4:13"),
            "{}",
            checked.report
        );
    }
}

/// CTRL-10, GEN-2d, GEN-6g, GEN-8d: only the selected size reads k.
/// The implementation supplies its own k independently of the public one.
#[test]
fn requested_size_follows_only_the_selected_arm() {
    for (guard, yes, no, reads_k) in [
        ("true", "2", "k", false),
        ("false", "k", "2", false),
        ("D == 0", "2", "k", false),
        ("D == 0", "k", "2", true),
        ("(if true { true } else { true })", "k", "2", true),
        ("(if true { true } else { true })", "2", "k", false),
    ] {
        let checked = module(&format!(
            r#"operator sized<const D: i64, const k: i64 = 1 // D, const n: i64 = if {guard} {{ {yes} }} else {{ {no} }}>(v: i64) -> list<i64, n>
impl const fn sized<const D: i64, const k: i64 = 3, const n: i64 = 2>(v: i64) -> list<i64, n> => [for i in 0..<n: v]
instantiate sized<0>
"#
        ));
        if reads_k {
            assert_eq!(
                checked.summary(),
                ["m.hgl:4:13 type/generic.argument_constant GEN-8"],
                "{}",
                checked.report
            );
        } else {
            assert_eq!(checked.summary(), NONE, "{}", checked.report);
        }
    }
}

/// GEN-8, GEN-13, NUM-12: both function and operator requests check
/// the integer division once their argument supplies the default's type.
#[test]
fn required_defaults_check_the_selected_operator() {
    let checked = module(
        r#"const fn f<T, const N: T = 6 //{zero: .nan} 2>(x: T) -> T => N
const fn h<const A: i64, const N: i64 = 6 //{zero: .nan} A>() -> i64 => N
operator op<T, const N: T = 6 //{zero: .nan} 2>(x: T) -> T
impl const fn op<T, const N: T>(x: T) -> T => N
instantiate f<i64>, h<2>, op<i64>
"#,
    );
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:3:43 operator/operator.no_candidate OPS-1",
            "m.hgl:6:13 operator/operator.no_candidate OPS-1",
            "m.hgl:6:27 operator/operator.no_candidate OPS-1",
        ],
        "{}",
        checked.report
    );
}

/// GEN-8a.3, GEN-5 A4, GEN-6d.2: a result-only parameter may stand
/// for no result until the request gives it a type.
#[test]
fn a_candidate_without_a_result_cannot_supply_a_requested_value() {
    let checked = module(concat!(
        "operator visit<R>(x: i64) -> R\n",
        "impl const fn visit(x: i64) {}\n",
        "operator record<T>(x: T)\n",
        "impl const fn record(x: i64) {}\n",
        "instantiate visit<_>, record<i64>\n",
        "instantiate visit<i64>\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:7:13 operator/operator.no_candidate GEN-8"],
        "{}",
        checked.report
    );
}

/// GEN-8a.3, GEN-8b: any fills a fixed slot or a pack entry for admission.
#[test]
fn written_any_requires_an_operator_candidate() {
    let checked = module(concat!(
        "operator pick<T>(x: T) -> i64\n",
        "operator packed<...Ts>(xs: ...Ts) -> i64\n",
        "instantiate pick<any>, packed<any>, pick<_>\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:4:13 operator/operator.no_candidate GEN-8",
            "m.hgl:4:24 operator/operator.no_candidate GEN-8",
        ],
        "{}",
        checked.report
    );
}

/// FN-19, CTRL-16, TYPE-18: a concrete spread must check the selected arguments.
#[test]
fn a_direct_type_guard_does_not_hide_an_argument_mismatch() {
    let checked = module(
        r#"const fn pair(number: i64, text: str) -> i64 => number
const fn through<...Ts>(items: ...Ts) -> i64 =>
    pair(...{for k in arg_keys(Ts): if type(items[k]) == type("") { "ok" } else { "wrong" }})
const fn run_bad() -> i64 => through(1, "x")
"#,
    );
    assert!(
        checked
            .summary()
            .iter()
            .any(|line| line.contains("type/type.mismatch")),
        "{}",
        checked.report
    );
}

/// UNIT-13, GEN-8: a struct constant and its fields written out are one
/// argument, so a request with each asks for one instance (#5750).
#[test]
fn standalone_instantiation_reads_a_struct_constant_as_its_fields() {
    for (definition, requests, count) in [
        (
            "const fn amount<const s: S>() -> i64 => s.a\n",
            "amount<C>, amount<S(a: 1)>",
            1,
        ),
        (
            "const fn amount<const s: S>() -> i64 => s.a\n",
            "amount<C>, amount<S(a: 2)>",
            2,
        ),
        (
            "const fn amount<T, const s: T>() -> i64 => 1\n",
            "amount<S, C>, amount<S, S(a: 1)>",
            1,
        ),
    ] {
        let source = format!(
            "struct S {{ a: i64 }}\nconst C: S = S(a: 1)\n{definition}instantiate {requests}\n"
        );
        let checked = module(&source);
        assert_eq!(checked.summary(), NONE, "{source}{}", checked.report);
        let made = &checked.modules()[0].instantiation_requests;
        assert_eq!(made.len(), count, "{source}{made:?}");
    }
}
