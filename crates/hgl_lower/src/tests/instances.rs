//! The identity of an instance requested by a call with captured arguments.

use hgl_analyser::LayoutChecks;
use std::ptr;

use hgl_analyser::hir::{Argument, Callee, ExprKind, PackKey, walk_statements};
use hgl_analyser::{Constant, ConstantValue, Detail, Program, Scalar, Type};

use crate::instances::{CallableLimit, CallableLimits, Suffixes};

use super::{LIMITS, PASSES, body, declaration, program, returned};

const TEST_CALLABLE_LIMITS: CallableLimits = CallableLimits {
    size: 1,
    total: usize::MAX,
    depth: 1,
    growth: 1,
};

fn call(body: &hgl_analyser::hir::Body) -> (&Callee, &[Argument]) {
    let ExprKind::Call {
        callee, arguments, ..
    } = &returned(body).kind
    else {
        panic!("fixture returns a call");
    };
    (callee, arguments)
}

/// FN-12, FN-20, GEN-2: a guard and body can both forward the borrowed
/// list to a concrete reader. Direct results can take ownership at return.
#[test]
fn list_reads_record_the_selected_instance_and_accept_list_results() {
    let program = program(&[(
        "m.hgl",
        r#"module m
errors { "input.empty" }
const fn oldest<T>(xs: list<T>) -> T => xs[0]
const fn checked(xs: list<i64>) -> i64
    expect oldest(xs) > 0 raises "input.empty"
=> oldest(xs)
const fn kept(xs: list<i64>) -> list<i64> => xs
const fn mixed(xs: list<i64>, saved: list<i64>) -> list<i64> {
    let ys = xs
    let zs = ys
    let held = saved
    if zs[0] > 0 { return held }
    return [for x in zs: x * x]
}
"#,
    )]);
    let mut diagnostics = hgl_diagnostics::Diagnostics::new();
    let limits = CallableLimits {
        size: 128,
        total: usize::MAX,
        depth: 16,
        growth: 16,
    };
    let lowered = crate::lower(&program, limits, PASSES, &mut diagnostics);
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    let module = program.module_index("m").expect("fixture module");
    let find = |name: &str| {
        let index = declaration(&program.modules[module], name);
        lowered.functions.get((module, index), None).unwrap()
    };
    let calls = find("checked").list_calls[0].as_ref().unwrap();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].function, calls[1].function);
    let oldest = declaration(&program.modules[module], "oldest");
    assert_eq!(calls[0].function.declaration, (module, oldest));
    assert!(calls[0].function.instance.is_some());
    assert!(find("kept").list_calls[0].as_ref().unwrap().is_empty());
    // EXPR-3, EXPR-17: immutable aliases inherit the use of their source.
    let mixed = find("mixed");
    assert!(mixed.list_calls[0].is_some());
    assert!(mixed.list_calls[1].as_ref().unwrap().is_empty());
}

/// TST-1, TYPE-8 and UNIT-13: the box and its member both name the
/// test-local enum, independently of the declaration's position.
#[test]
fn test_local_enum_constants_identify_distinct_instances() {
    let program = program(&[(
        "m.hgl",
        r#"module m
struct Box<const Tag: any> { value: i64 }
const fn keep<T>(value: T) -> T => value

test first {
    enum Mode { x }
    assert keep(Box<Mode.x>(value: 1)).value == 1
}

test second {
    enum Mode { x }
    assert keep(Box<Mode.x>(value: 2)).value == 2
}
"#,
    )]);
    let module = program.module_index("m").expect("fixture module");
    let keep = declaration(&program.modules[module], "keep");
    let instances = crate::tests::typed(&program, TEST_CALLABLE_LIMITS);
    let keys: Vec<_> = instances
        .declared(module, keep)
        .iter()
        .map(|instance| {
            let ty = &instance.signature.parameters[0].ty;
            let Type::Named { arguments, .. } = ty else {
                panic!("expected Box<Mode.x>");
            };
            let tag = hgl_analyser::instance_set::GenericArg::of(&program, &arguments[0]);
            let key = crate::canonical::canonical(&program, ty)
                .expect("the concrete argument has a canonical type");
            assert_eq!(key, format!("m::Box<{}>", tag.text().unwrap()));
            key
        })
        .collect();
    assert_eq!(
        keys,
        [
            "m::Box<any<m::first::Mode>(m::first::Mode.x)>",
            "m::Box<any<m::second::Mode>(m::second::Mode.x)>",
        ]
    );
}

/// FN-8, GEN-2, GEN-10: a named pack's types and source keys identify the
/// instance. The same declaration and shape share that instance across
/// call sites and modules, even with different argument values.
#[test]
fn named_pack_instances_are_shared_by_shape() {
    let program = program(&[
        (
            "library.hgl",
            r#"module library
export const fn keep<...Fields>(fixed: i64, fields: ...{Fields}) -> i64 => fixed
"#,
        ),
        (
            "first.hgl",
            r#"module first
use library::{keep}
const fn one() -> i64 => keep(1, left: 2, right: true)
const fn two() -> i64 => keep(3, left: 4, right: false)
const fn renamed() -> i64 => keep(5, other: 6, right: true)
const fn retyped() -> i64 => keep(7, left: false, right: true)
"#,
        ),
        (
            "second.hgl",
            r#"module second
use library as lib
const fn three() -> i64 => lib::keep(8, left: 9, right: false)
"#,
        ),
    ]);

    let module = program.module_index("library").expect("library module");
    let index = declaration(&program.modules[module], "keep");
    assert!(matches!(
        program.modules[module].details[index],
        Detail::Callable(_)
    ));
    let instances = crate::tests::typed(&program, TEST_CALLABLE_LIMITS);
    assert_eq!(instances.declared(module, index).len(), 3);

    let (callee, arguments) = call(body(&program, "first", "one"));
    let original = instances
        .find_call(&program, callee, arguments)
        .expect("the first call has an instance");
    for (path, name) in [("first", "two"), ("second", "three")] {
        let (callee, arguments) = call(body(&program, path, name));
        let instance = instances
            .find_call(&program, callee, arguments)
            .expect(name);
        assert!(ptr::eq(instance, original), "{path}::{name}");
    }

    for (name, expected_key) in [
        ("one", ["1[left]:i64", "1[right]:bool"]),
        ("renamed", ["1[other]:i64", "1[right]:bool"]),
        ("retyped", ["1[left]:bool", "1[right]:bool"]),
    ] {
        let (callee, arguments) = call(body(&program, "first", name));
        let instance = instances
            .find_call(&program, callee, arguments)
            .expect(name);
        assert_eq!(pack_entries(instance), expected_key);
        assert_eq!(ptr::eq(instance, original), name == "one", "{name}");
        assert_eq!(instance.signature.parameters.len(), 3, "{name}");
        assert!(instance.pack_use.is_none(), "{name}");
        for (position, argument) in arguments.iter().enumerate() {
            assert_eq!(instance.parameter(argument), Some(position), "{name}");
            let parameter = &instance.signature.parameters[position];
            assert_eq!(parameter.ty, argument.value.ty, "{name}");
            assert_eq!(instance.body.locals[position].ty, parameter.ty, "{name}");
            assert!(parameter.pack.is_none(), "{name}");
        }
    }
}

/// FN-8, GEN-2, GEN-10: ordered heterogeneous positional captures
/// distinguish types at different positions. Explicit type arguments
/// and inference of those same types request the same instance.
#[test]
fn positional_pack_identity_includes_order_and_length() {
    let program = program(&[(
        "m.hgl",
        r#"module m
const fn gather<...Items>(items: ...Items) -> i64 => 1
const fn inferred() -> i64 => gather(1, false)
const fn explicit() -> i64 => gather<i64, bool>(2, true)
const fn reversed() -> i64 => gather(true, 3)
const fn shorter() -> i64 => gather(4)
"#,
    )]);
    let module = program.module_index("m").expect("fixture module");
    let index = declaration(&program.modules[module], "gather");
    assert!(matches!(
        program.modules[module].details[index],
        Detail::Callable(_)
    ));
    let instances = crate::tests::typed(&program, TEST_CALLABLE_LIMITS);
    assert_eq!(instances.declared(module, index).len(), 3);

    let (callee, arguments) = call(body(&program, "m", "inferred"));
    let inferred = instances
        .find_call(&program, callee, arguments)
        .expect("the inferred instance");
    let (callee, arguments) = call(body(&program, "m", "explicit"));
    let explicit = instances
        .find_call(&program, callee, arguments)
        .expect("the explicitly typed instance");
    assert!(ptr::eq(inferred, explicit));

    for (name, key, types) in [
        (
            "inferred",
            &["0[0]:i64", "0[1]:bool"][..],
            &[Scalar::I64, Scalar::Bool][..],
        ),
        (
            "reversed",
            &["0[0]:bool", "0[1]:i64"][..],
            &[Scalar::Bool, Scalar::I64][..],
        ),
        ("shorter", &["0[0]:i64"][..], &[Scalar::I64][..]),
    ] {
        let (callee, arguments) = call(body(&program, "m", name));
        let instance = instances
            .find_call(&program, callee, arguments)
            .expect(name);
        assert_eq!(pack_entries(instance), key);
        let expected: Vec<_> = types.iter().copied().map(Type::Scalar).collect();
        let parameters: Vec<_> = instance
            .signature
            .parameters
            .iter()
            .map(|parameter| parameter.ty.clone())
            .collect();
        assert_eq!(parameters, expected, "{name}");
    }
}

/// FN-8, GEN-10: a homogeneous pack with no generic parameters still
/// needs one instance for each arity, including the empty pack.
#[test]
fn homogeneous_pack_instances_include_empty_and_nonempty_shapes() {
    let program = program(&[(
        "m.hgl",
        r#"module m
const fn gather(items: ...i64) -> i64 => 1
const fn empty() -> i64 => gather()
const fn one() -> i64 => gather(1)
const fn two() -> i64 => gather(2, 3)
const fn also_two() -> i64 => gather(4, 5)
"#,
    )]);
    let module = program.module_index("m").expect("fixture module");
    let index = declaration(&program.modules[module], "gather");
    let instances = crate::tests::typed(&program, TEST_CALLABLE_LIMITS);
    assert_eq!(instances.declared(module, index).len(), 3);

    for (name, arity) in [("empty", 0), ("one", 1), ("two", 2), ("also_two", 2)] {
        let (callee, arguments) = call(body(&program, "m", name));
        let instance = instances
            .find_call(&program, callee, arguments)
            .expect(name);
        assert_eq!(instance.signature.parameters.len(), arity, "{name}");
        for (position, argument) in arguments.iter().enumerate() {
            assert_eq!(instance.parameter(argument), Some(position), "{name}");
            assert_eq!(
                instance.signature.parameters[position].ty,
                Type::Scalar(Scalar::I64)
            );
        }
    }
}

/// A backend can only project the identities supplied by lowering. Even an
/// unused concrete parameter needs the selected field type for its layout.
#[test]
fn checked_layout_projection_reads_only_reached_applications() {
    let program = program(&[(
        "m.hgl",
        r#"module m
const fn values<T>() -> list<T> => []
operator pick<A,R>(value: A) -> R
impl const fn pick(value: list<i64>) -> bool { return true }
impl const fn pick(value: list<str>) -> str { return "cold" }
struct Marker<const Kind: Type> { id: i64 }
struct Frame<T> requires T in {i64, str} { tag: Marker<type(pick(values<T>()))> }
const fn unused(x: Frame<i64>) -> i64 => 3
"#,
    )]);
    let module = program.module("m").unwrap();
    let Detail::Struct(frame) = &module.details[declaration(module, "Frame")] else {
        panic!("fixture defines Frame");
    };
    let field = &frame.members[0].ty;
    let project = |scalar| {
        let argument = hgl_analyser::Argument::Type(Type::Scalar(scalar));
        program.checked_layout_type(field, &[(frame.generics[0].at, &argument)])
    };
    let identity = |ty: Type| {
        let Type::Named { mut arguments, .. } = ty else {
            panic!("field has type Marker");
        };
        let Some(hgl_analyser::Argument::Constant(c)) = arguments.pop() else {
            panic!("Marker takes a constant");
        };
        c.value
    };
    assert!(matches!(
        identity(project(Scalar::I64)),
        hgl_analyser::ConstantValue::InstanceTypeQuery { .. }
    ));
    crate::tests::typed(&program, TEST_CALLABLE_LIMITS);
    assert!(matches!(
        identity(project(Scalar::I64)),
        hgl_analyser::ConstantValue::Type(ty) if *ty == Type::Scalar(Scalar::Bool)
    ));
    assert!(matches!(
        identity(project(Scalar::Str)),
        hgl_analyser::ConstantValue::InstanceTypeQuery { .. }
    ));
}

/// GEN-8: `instantiate` materializes concrete generic functions and matching
/// operator candidates in lowering without requiring a call, while keeping
/// open `_` slots uninstantiated and respecting `requires` and test scoping.
#[test]
fn instantiate_materializes_concrete_functions_and_operator_candidates() {
    let program = program(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "operator choose<T>(value: T) -> i64\n",
            "impl const fn choose<T>(value: T) -> i64 requires T in {i64, f64} => 7\n",
            "impl const fn choose<U>(value: list<U>) -> i64 => 9\n",
            "operator pair<T, U>(first: T, second: U) -> i64\n",
            "impl const fn pair<T, U>(first: T, second: U) -> i64 => 1\n",
            "impl const fn pair<T>(first: T, second: str) -> i64 => 2\n",
            "const fn direct<T>(value: T) -> T => value\n",
            "fn direct<T>(value: T) -> T => value\n",
            "operator doubled<T>(value: T) -> T\n",
            "impl const fn doubled<T>(value: T) -> T requires add_(T, T) -> T => value + value\n",
            "instantiate choose<i64>, choose<list<str>>\n",
            "instantiate pair<i64, _>\n",
            "instantiate direct<i64>, direct<_>\n",
            "instantiate doubled<i64>\n",
            "test scoped {\n",
            "    impl const fn choose<T>(value: T) -> i64 requires T == bool => 11\n",
            "    assert true\n",
            "}\n",
        ),
    )]);
    let module_index = program.module_index("m").unwrap();
    let module = &program.modules[module_index];
    let instances = crate::tests::typed(&program, TEST_CALLABLE_LIMITS);

    // Operator `choose`: first impl matches `i64`,
    // second impl matches `list<str>` with `U = str`, test-scoped impl is excluded.
    let choose_impls: Vec<usize> = module
        .declarations
        .iter()
        .enumerate()
        .filter(|(_, d)| d.name == "choose" && d.kind.candidate().is_some())
        .map(|(index, _)| index)
        .collect();
    assert_eq!(choose_impls.len(), 3);
    assert_eq!(
        instances
            .declared(module_index, choose_impls[0])
            .iter()
            .map(|instance| instance.suffix.as_str())
            .collect::<Vec<_>>(),
        ["i64"]
    );
    assert_eq!(
        instances
            .declared(module_index, choose_impls[1])
            .iter()
            .map(|instance| instance.suffix.as_str())
            .collect::<Vec<_>>(),
        ["str"]
    );
    assert!(instances.declared(module_index, choose_impls[2]).is_empty());

    // Operator `pair<i64, _>`: generic `<T, U>` stays open, while `<T>` with
    // fixed `second: str` closes and materializes for `T = i64`.
    let pair_impls: Vec<usize> = module
        .declarations
        .iter()
        .enumerate()
        .filter(|(_, d)| d.name == "pair" && d.kind.candidate().is_some())
        .map(|(index, _)| index)
        .collect();
    assert_eq!(pair_impls.len(), 2);
    assert!(instances.declared(module_index, pair_impls[0]).is_empty());
    assert_eq!(
        instances
            .declared(module_index, pair_impls[1])
            .iter()
            .map(|instance| instance.suffix.as_str())
            .collect::<Vec<_>>(),
        ["i64"]
    );

    // Paired `direct`: both value and temporal roles materialize for `i64`;
    // `direct<_>` stays open.
    let direct_decls: Vec<usize> = module
        .declarations
        .iter()
        .enumerate()
        .filter(|(_, d)| d.name == "direct")
        .map(|(index, _)| index)
        .collect();
    assert_eq!(direct_decls.len(), 2);
    for decl in direct_decls {
        assert_eq!(
            instances
                .declared(module_index, decl)
                .iter()
                .map(|instance| instance.suffix.as_str())
                .collect::<Vec<_>>(),
            ["i64"]
        );
    }

    // Operator `doubled<i64>` with GEN-16 `requires add_(T, T) -> T` answers
    // its requirement and materializes cleanly.
    let doubled_impl = module
        .declarations
        .iter()
        .position(|d| d.name == "doubled" && d.kind.candidate().is_some())
        .unwrap();
    assert_eq!(
        instances
            .declared(module_index, doubled_impl)
            .iter()
            .map(|instance| instance.suffix.as_str())
            .collect::<Vec<_>>(),
        ["i64"]
    );
}

/// GEN-8, GEN-6, TYPE-8, TYPE-10 and TYPE-14: `instantiate` materialization
/// never binds a candidate generic to `any`, applies parameter vs result
/// admission in their respective directions (the extent of a
/// list, nullable inputs, and covariant result checks), and
/// leaves an omitted zero-minimum trailing pack open.
#[test]
fn instantiate_materialization_honors_any_variance_and_omitted_packs() {
    let program = program(&[(
        "m.hgl",
        concat!(
            "module m\n",
            // The type that the request gives the public `T` is the candidate's
            // own `T` too (GEN-6b.3).
            "operator choose_member<R, T>(value: T) -> R\n",
            "impl const fn choose_member<T>(value: T) -> T => value\n",
            "operator inspect_any<R>(value: any) -> i64\n",
            "impl const fn inspect_any<R, T>(value: any) -> i64 => 7\n",
            "const fn direct_any<T>(value: T) -> i64 => 7\n",
            // The extent of a requested fixed-size list binds the candidate's (TYPE-10).
            "operator energy<T, const N: i64>(values: list<T, N>) -> i64\n",
            "impl const fn energy<U, const M: i64>(values: list<U, M>) -> i64 => 0\n",
            // GEN-6b, GEN-6d: matching nullable inputs and a plain result for T?.
            "operator nullable_param<T>(fallback: T, value: T?) -> T?\n",
            "impl const fn nullable_param<U>(fallback: U, value: U?) -> U => fallback\n",
            "operator pick_result<T, R>(value: T) -> R\n",
            "impl const fn pick_result<U>(value: U) -> U? => null\n",
            "operator list_result<T, R>(value: T) -> R\n",
            "impl const fn list_result<U>(value: U) -> list<U> => []\n",
            // Omitted zero-minimum trailing pack stays open; written pack materializes.
            "const fn omitted_pack<T, ...Ts>(value: tuple<...Ts>) -> i64 => 0\n",
            "const fn written_pack<T, ...Ts>(value: tuple<...Ts>) -> i64 => 0\n",
            // Inherited-parent struct parameter widening (GEN-5, TYPE-3)
            // and an `any` candidate result.
            "abstract struct Base { x: i64 }\n",
            "struct Child : Base { y: i64 }\n",
            "operator pick_base<T, V>(value: T, other: V) -> i64\n",
            "impl const fn pick_base<U>(value: Base, other: U) -> i64 => 0\n",
            "operator pick_any_result<R>(value: R) -> any
",
            "impl const fn pick_any_result<T>(value: T) -> any => 1\n",
            "instantiate choose_member<i64, i64>\n",
            "instantiate inspect_any<i64>\n",
            "instantiate direct_any<any>\n",
            "instantiate energy<i64, 2>\n",
            "instantiate nullable_param<i64>\n",
            "instantiate pick_result<str, str?>\n",
            "instantiate list_result<str, list<str>>\n",
            "instantiate omitted_pack<i64>\n",
            "instantiate written_pack<i64, str, bool>\n",
            "instantiate pick_base<Child, Child>\n",
            "instantiate pick_any_result<i64>\n",
        ),
    )]);
    let module_index = program.module_index("m").unwrap();
    let module = &program.modules[module_index];
    let instances = crate::tests::typed(&program, TEST_CALLABLE_LIMITS);
    let suffixes = |name: &str, candidate: bool| -> Vec<&str> {
        let index = module
            .declarations
            .iter()
            .position(|d| d.name == name && d.kind.candidate().is_some() == candidate)
            .unwrap_or_else(|| panic!("missing declaration {name}"));
        instances
            .declared(module_index, index)
            .iter()
            .map(|instance| instance.suffix.as_str())
            .collect()
    };

    // `choose_member<i64, i64>` binds `T = i64`;
    // `inspect_any<i64>` leaves `T` unbound; `direct_any<any>` is not concrete.
    assert_eq!(suffixes("choose_member", true), ["i64"]);
    assert!(suffixes("inspect_any", true).is_empty());
    assert!(suffixes("direct_any", false).is_empty());

    // The requested extent is the instance's.
    assert_eq!(suffixes("energy", true).len(), 1);

    // The nullable input binds U, and the requested nullable
    // and unsized list results admit their matching candidates.
    assert_eq!(suffixes("nullable_param", true), ["i64"]);
    assert_eq!(suffixes("pick_result", true), ["str"]);
    assert_eq!(suffixes("list_result", true), ["str"]);

    // Omitted trailing zero-minimum pack stays open; explicit pack materializes.
    assert!(suffixes("omitted_pack", false).is_empty());
    assert_eq!(suffixes("written_pack", false).len(), 1);

    // A `Base` parameter admits `Child`, and an `any` result
    // matches `pick_any_result<i64>` just like an ordinary call.
    assert_eq!(suffixes("pick_base", true), ["m__Child"]);
    assert_eq!(suffixes("pick_any_result", true), ["i64"]);
}

/// GEN-2, FN-1: lowering writes the instance the analyser read when it
/// checked the const input its compile-time check reads; it reads no
/// body a second time (hgl-compiler#1040). A second search makes no new
/// instance either.
#[test]
fn lowering_writes_the_instances_the_analyser_checked() {
    let program = program(&[(
        "m.hgl",
        r#"module m
const fn show(const pattern: str, value: f64) -> str => format(pattern, value)
const fn first() -> str => show("{}", 1.5)
const fn second() -> str => show("{}!", 2.5)
"#,
    )]);
    let module = program.module_index("m").expect("fixture module");
    let show = declaration(&program.modules[module], "show");
    let analysed = program.instances().instances().len();
    let instances = crate::tests::typed(&program, TEST_CALLABLE_LIMITS);
    let made = instances.declared(module, show);
    assert_eq!(made.len(), 2, "one instance for each pattern");
    for instance in made {
        assert!(program.instances().analysed(instance.id));
        assert_eq!(
            program.instance(instance.id).state(),
            hgl_analyser::InstanceState::Checked
        );
        assert_eq!(program.instance(instance.id).key(), instance.key());
    }
    let after = program.instances().instances().len();
    let again = crate::tests::typed(&program, TEST_CALLABLE_LIMITS);
    let ids: Vec<_> = again
        .declared(module, show)
        .iter()
        .map(|instance| instance.id)
        .collect();
    assert_eq!(
        ids,
        made.iter().map(|instance| instance.id).collect::<Vec<_>>()
    );
    assert_eq!(program.instances().instances().len(), after);
    assert!(after >= analysed);
}

/// FN-17: a function given at a parameter of function type makes an
/// instance of its own, which a target asks for after analysis. It is
/// an entry of the same table, read with no error.
#[test]
fn a_function_specialisation_is_an_entry_of_the_table() {
    let program = program(&[(
        "m.hgl",
        r#"module m
const fn apply(f: const fn(i64) -> i64, value: i64) -> i64 => f(value)
const fn identity(value: i64) -> i64 => value
const fn first() -> i64 => apply(identity, 1)
const fn second() -> i64 => apply(identity, 2)
"#,
    )]);
    let module = program.module_index("m").expect("fixture module");
    let apply = declaration(&program.modules[module], "apply");
    let limits = CallableLimits {
        size: 1000,
        total: usize::MAX,
        depth: 64,
        growth: 4,
    };
    let instances = crate::tests::typed(&program, limits);
    let made = instances.declared(module, apply);
    assert_eq!(made.len(), 1, "one function, one instance");
    let key = made[0].key();
    assert!(matches!(
        key.functions.as_slice(),
        [(0, hgl_analyser::instance_set::FunctionKey::Declared { .. })]
    ));
    assert_eq!(program.instances().find(key), Some(made[0].id));
}

/// FN-17: the budget spans roots and the calls they make. A repeated key
/// is free, a declined request leaves room for a smaller one, and a new
/// pass gets a fresh budget even with the same checked program.
#[test]
fn callable_copies_share_one_budget_per_pass() {
    let program = program(&[(
        "m.hgl",
        r#"module m
const fn apply(f: const fn(i64) -> i64, value: i64) -> i64 => f(value)
const fn outer(f: const fn(i64) -> i64, value: i64) -> i64 => apply(f, value)
const fn identity(value: i64) -> i64 => value
const fn first() -> i64 => outer(identity, 1)
const fn repeat() -> i64 => outer(identity, 2)
const fn wide() -> i64 => apply(fn(n) => n + 1, 3)
const fn plain<T>(value: T) -> T => value
const fn last() -> i64 => plain(4)
const fn again() -> i64 => outer(identity, 5)
"#,
    )]);
    let limits = CallableLimits {
        size: 1000,
        // Nine nodes for outer and seven for apply, including the
        // forwarded argument at each use.
        total: 16,
        depth: 64,
        growth: 4,
    };
    for _ in 0..2 {
        let instances = crate::tests::typed(&program, limits);
        let lookup = |name| {
            let (callee, arguments) = call(body(&program, "m", name));
            instances.find_call(&program, callee, arguments)
        };
        assert_eq!(lookup("first").unwrap().id, lookup("repeat").unwrap().id);
        assert!(lookup("wide").is_none());
        let (callee, arguments) = call(body(&program, "m", "wide"));
        assert_eq!(
            instances.callable_limit(&program, callee, arguments),
            Some(hgl_analyser::CallableLimit::Total)
        );
        assert!(lookup("last").is_some());
        assert_eq!(lookup("first").unwrap().id, lookup("again").unwrap().id);
        let module = program.module_index("m").unwrap();
        let apply = declaration(&program.modules[module], "apply");
        assert_eq!(instances.declared(module, apply).len(), 1);
    }
    let tight = CallableLimits {
        total: 15,
        ..limits
    };
    let mut diagnostics = hgl_diagnostics::Diagnostics::new();
    let made = hgl_analyser::monomorphise(&program, tight, &mut diagnostics);
    let (callee, arguments) = call(body(&program, "m", "first"));
    let outer = made.find_call(&program, callee, arguments).unwrap();
    let (callee, arguments) = call(&made.instances()[outer].body);
    assert_eq!(
        made.callable_limit(&program, callee, arguments),
        Some(hgl_analyser::CallableLimit::Total)
    );
    assert!(made.declined().contains(&(
        returned(&made.instances()[outer].body).at,
        hgl_analyser::CallableLimit::Total,
    )));
}

/// FN-17, CEVAL-1: the target of a generic eval spends the budget of the pass
/// as any other call does: what the same call costs in a graph is what it
/// costs here. Where it is declined, wiring the eval copies no function for
/// it, and its trace is still replayed as what the input is.
#[test]
fn a_generic_evals_target_spends_the_budget_of_the_pass() {
    const DECLARED: &str = r#"module m
fn applied<T>(f: const fn(T) -> T, x: atomic<T>) -> atomic<T> { when { return f(x) } }
const fn same(xs: list<i64>) -> list<i64> => xs
const fn other(xs: list<i64>) -> list<i64> => xs
"#;
    const ORDINARY: &str =
        "fn ordinary(x: atomic<list<i64>>) -> atomic<list<i64>> => applied(same, x)\n";
    const EVALS: &str = r#"test budget {
    assert eval applied(same, [[1, 2]]) == [[1, 2]]
    assert eval applied(other, [[3, 4]]) == [[3, 4]]
    assert eval applied(same, [[5, 6]]) == [[5, 6]]
}
"#;
    let with = |rest: &str| program(&[("m.hgl", &format!("{DECLARED}{rest}"))]);
    let fixture = || with(EVALS);
    let limits = |total: usize| CallableLimits {
        size: 1000,
        total,
        depth: 64,
        growth: 4,
    };
    // The evals of the test, each with its type and its target's call.
    let evals = |program: &Program| {
        let unit = program.module("m").expect("fixture module");
        let body = unit.test_bodies[0].as_ref().expect("a test body");
        let mut found = Vec::new();
        walk_statements(&body.statements, &mut |value| {
            if let ExprKind::Eval { call, .. } = &value.kind {
                found.push((value.ty.clone(), (**call).clone()));
            }
        });
        assert_eq!(found.len(), 3);
        found
    };
    // How many instances of `applied` with its function the table has.
    let copies = |program: &Program| {
        let module = program.module_index("m").expect("fixture module");
        let applied = declaration(&program.modules[module], "applied");
        let table = program.instances();
        let made = table.instances().iter();
        made.filter(|made| {
            let key = made.key();
            key.declaration == (module, applied) && !key.functions.is_empty()
        })
        .count()
    };
    // The instance that each eval's target has in a pass with `total` nodes to
    // spend, and where the pass declined one.
    let pass = |program: &Program, total: usize| {
        let mut diagnostics = hgl_diagnostics::Diagnostics::new();
        let made = hgl_analyser::monomorphise(program, limits(total), &mut diagnostics);
        assert!(diagnostics.is_empty(), "{diagnostics:?}");
        let (core, replay) =
            crate::instances::core_function(program, "replay").expect("core has a replay");
        let (_, record) =
            crate::instances::core_function(program, "record").expect("core has a record");
        let whole = Type::Atomic(Box::new(Type::List {
            element: Box::new(Type::Scalar(Scalar::I64)),
            size: None,
        }));
        let targets: Vec<_> = evals(program)
            .iter()
            .map(|(ty, call)| {
                let wiring = crate::instances::run_wiring(program, call, ty).expect("a wiring");
                let [(_, input)] = wiring.inputs.as_slice() else {
                    panic!("one trace is replayed")
                };
                assert_eq!(*input, whole);
                assert_eq!(wiring.result.as_ref(), Some(&whole));
                for function in [replay, record] {
                    let generics = [hgl_analyser::Argument::Type(whole.clone())];
                    assert!(made.find(program, (core, function), &generics).is_some());
                }
                let ExprKind::Call {
                    callee, arguments, ..
                } = &call.kind
                else {
                    panic!("an eval takes a call")
                };
                made.find_call(program, callee, arguments)
            })
            .collect();
        (targets, made.declined())
    };
    let total = CallableLimit::Total;
    let places = |program: &Program| -> Vec<_> {
        let calls = evals(program).into_iter();
        calls.map(|(_, call)| (call.at, total)).collect()
    };

    // What the call costs, from a program with no eval: the least total that
    // admits it where a graph makes it.
    let plain = with(ORDINARY);
    let (callee, arguments) = call(body(&plain, "m", "ordinary"));
    let cost = (0..1000)
        .find(|&nodes| {
            let made = crate::tests::typed(&plain, limits(nodes));
            made.find_call(&plain, callee, arguments).is_some()
        })
        .expect("a total that admits the call");
    assert!(cost > 1);

    // One node short, in a program that no pass has run on.
    let short = fixture();
    let (targets, declined) = pass(&short, cost - 1);
    assert_eq!(targets, [None; 3]);
    assert_eq!(declined, places(&short));
    assert_eq!(copies(&short), 0);

    // The exact fit: the first target takes the whole budget, the second has
    // none left, and the third is the first again, which is free.
    let exact = fixture();
    let (targets, declined) = pass(&exact, cost);
    assert!(targets[0].is_some());
    assert_eq!(targets, [targets[0], None, targets[0]]);
    assert_eq!(declined, [places(&exact)[1]]);
    assert_eq!(copies(&exact), 1);

    // Twice that admits both, each charged once.
    let (targets, declined) = pass(&fixture(), 2 * cost);
    assert!(targets.iter().all(Option::is_some));
    assert_eq!(targets[0], targets[2]);
    assert_ne!(targets[0], targets[1]);
    assert!(declined.is_empty());
}

/// CEVAL-1, GEN-2d: a generic default that was still open when the eval was
/// read is completed for its wiring as for the request of its target. The
/// replay and the record have the types that the admitted instance has, a
/// fixed input's and a pack entry's (FN-8), whose `atomic` no trace tells.
#[test]
fn an_evals_wiring_completes_an_open_generic_default() {
    let sized = |value: ConstantValue| Type::List {
        element: Box::new(Type::Scalar(Scalar::I64)),
        size: Some(Constant {
            text: String::new(),
            value,
        }),
    };
    let three = || sized(ConstantValue::Int(3));
    let open_type = sized(ConstantValue::Unevaluated);
    let number = || Type::Scalar(Scalar::I64);
    for (source, input, result, read) in [
        (
            "fn held<const N: i64 = three()>(xs: list<i64, N>) -> list<i64, N> { when { return xs } }
test lengths { assert eval held<3>([[1, 2, 3]]) == [[1, 2, 3]] }
",
            three(),
            three(),
            open_type,
        ),
        (
            "fn packed<const N: i64 = three()>(xs: ...atomic<list<i64, N>>) -> i64 { when { return N } }
test lengths { assert eval packed<3>([[1, 2, 3]]) == [3] }
",
            Type::Atomic(Box::new(three())),
            number(),
            number(),
        ),
    ] {
        let text = format!("module m\nconst fn three() -> i64 => 3\n{source}");
        let program = program(&[("m.hgl", &text)]);
        let unit = program.module("m").expect("fixture module");
        let test = unit.test_bodies[0].as_ref().expect("a test body");
        let mut found = None;
        walk_statements(&test.statements, &mut |value| {
            if let ExprKind::Eval { call, .. } = &value.kind {
                found = Some((value.ty.clone(), (**call).clone()));
            }
        });
        let (trace, written) = found.expect("an eval");
        // The same call as a reading leaves it that could not work out
        // `three()`, with the type `read` for its result.
        let mut open = written.clone();
        open.ty = read;
        let ExprKind::Call {
            callee:
                Callee::Function {
                    generics,
                    defaulted,
                    ..
                },
            ..
        } = &mut open.kind
        else {
            panic!("an eval takes a call of a function")
        };
        generics[0] = hgl_analyser::Argument::Constant(Constant {
            text: "three()".to_owned(),
            value: ConstantValue::Unevaluated,
        });
        *defaulted = vec![0];

        let instances = crate::tests::typed(&program, LIMITS);
        let mut targets = Vec::new();
        for call in [&written, &open] {
            let wiring = crate::instances::run_wiring(&program, call, &trace).expect("a wiring");
            assert_eq!(wiring.inputs, [(0, input.clone())], "{source}");
            assert_eq!(wiring.result.as_ref(), Some(&result), "{source}");
            let ExprKind::Call {
                callee, arguments, ..
            } = &call.kind
            else {
                unreachable!("matched above")
            };
            let target = instances
                .find_call(&program, callee, arguments)
                .expect("the target is admitted");
            assert_eq!(target.signature.parameters[0].ty, input, "{source}");
            targets.push(target.id);
        }
        assert_eq!(targets[0], targets[1], "{source}");
    }
}

/// GEN-7, FN-17: the monomorphisation pass records the call outside every
/// instance that makes one (a root), the instances each body makes, and
/// each request the target's limits decline, with the limit.
#[test]
fn the_pass_records_roots_edges_and_declines() {
    let program = program(&[(
        "m.hgl",
        r#"module m
const fn apply(f: const fn(i64) -> i64, value: i64) -> i64 => f(value)
const fn outer(f: const fn(i64) -> i64, value: i64) -> i64 => apply(f, value)
const fn identity(value: i64) -> i64 => value
const fn first() -> i64 => outer(identity, 1)
"#,
    )]);
    let module = program.module_index("m").expect("fixture module");
    let outer = declaration(&program.modules[module], "outer");
    let apply = declaration(&program.modules[module], "apply");
    let limits = CallableLimits {
        size: 1000,
        total: usize::MAX,
        depth: 64,
        growth: 4,
    };
    let mut diagnostics = hgl_diagnostics::Diagnostics::new();
    let made = hgl_analyser::monomorphise(&program, limits, &mut diagnostics);
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    let position = |declaration| {
        made.instances()
            .iter()
            .position(|made| made.key.declaration == (module, declaration))
            .expect("an instance of the declaration")
    };
    let (outer, apply) = (position(outer), position(apply));
    assert!(made.roots().iter().any(|(_, index)| *index == outer));
    assert!(!made.roots().iter().any(|(_, index)| *index == apply));
    assert_eq!(made.instances()[outer].makes.len(), 1);
    assert_eq!(made.instances()[outer].makes[0].1, apply);
    assert!(made.declined().is_empty());

    let tight = CallableLimits {
        size: 1,
        total: usize::MAX,
        depth: 1,
        growth: 1,
    };
    let made = hgl_analyser::monomorphise(&program, tight, &mut diagnostics);
    // Core's own instances are not specialised with a function.
    assert!(
        made.instances()
            .iter()
            .all(|made| made.key.declaration.0 != module)
    );
    assert!(matches!(
        made.declined().as_slice(),
        [(_, hgl_analyser::CallableLimit::Size)]
    ));
}

/// FN-8, FN-17: which function a pack's entry is tells two instances apart,
/// and a call with the same one shares its instance. The function takes no
/// slot, and what it captures follows the declaration's parameters (FN-14).
#[test]
fn a_packs_function_identifies_the_instance_and_takes_no_slot() {
    let program = program(&[(
        "m.hgl",
        r#"module m
const fn apply(f: const fn(i64) -> i64, x: i64) -> i64 => f(x)
const fn both(f: const fn(i64) -> i64, g: const fn(i64) -> i64, x: i64) -> i64 => f(x) + g(x)
const fn picked<R, ...Ps, ...As>(g: const fn(...{Ps}) -> R, args: ...{As for g}) -> R => g(...args)
const fn add_one(x: i64) -> i64 => x + 1
const fn add_two(x: i64) -> i64 => x + 2
const fn one() -> i64 => picked(apply, add_one, 1)
const fn again() -> i64 => picked(apply, add_one, 2)
const fn other() -> i64 => picked(apply, add_two, 1)
const fn carried(j: i64, k: i64) -> i64 => picked(both, fn(x) => x + j, fn(x) => x * j + k, 1)
"#,
    )]);
    let limits = CallableLimits {
        size: 1000,
        total: usize::MAX,
        depth: 64,
        growth: 4,
    };
    let instances = crate::tests::typed(&program, limits);
    let instance = |name: &str| {
        let (callee, arguments) = call(body(&program, "m", name));
        instances
            .find_call(&program, callee, arguments)
            .expect(name)
    };
    let names = |name: &str| -> Vec<String> {
        let parameters = &instance(name).signature.parameters;
        parameters.iter().map(|given| given.name.clone()).collect()
    };
    assert!(ptr::eq(instance("one"), instance("again")));
    assert!(!ptr::eq(instance("one"), instance("other")));
    assert_eq!(names("one"), ["pack_1_0_x"]);
    // The first function carries `j`, the second `j` and `k`.
    assert_eq!(
        names("carried"),
        [
            "pack_1_0_x",
            "fn_capture_1_0",
            "fn_capture_1_1",
            "fn_capture_1_2"
        ]
    );
    // Each argument of the call reaches a parameter of its own.
    let (_, arguments) = call(body(&program, "m", "carried"));
    let slots: Vec<_> = arguments
        .iter()
        .filter_map(|argument| instance("carried").parameter(argument))
        .collect();
    assert_eq!(slots, [1, 2, 3, 0]);
}

/// FN-8: the slot, key and type of each entry the instance's packs hold,
/// as its key has them.
fn pack_entries(instance: &crate::instances::Instance) -> Vec<String> {
    instance
        .key()
        .pack_entries
        .iter()
        .flatten()
        .map(|(slot, key, ty)| {
            let key = match key {
                hgl_analyser::hir::PackKey::Position(index) => index.to_string(),
                hgl_analyser::hir::PackKey::Name(name) => name.clone(),
            };
            format!("{slot}[{key}]:{}", ty.whole().expect("a whole type"))
        })
        .collect()
}

/// Spec #390 P1, shared with the emitter's test and the native run.
const COUNTERFOIL: &str = include_str!("../../../hgl_hgraph/tests/fixtures/demo.counterfoil.hgl");

/// The `instantiate` line of [`COUNTERFOIL`].
const COUNTERFOIL_REQUEST: &str = "instantiate countermark<i64, _>, countermark<str, bool>\n";

/// Each call in the body of a declaration of `module` that is no test, as
/// the declaration's name and the callee's `(module, declaration)`.
fn written_calls(program: &Program, module: usize) -> Vec<(String, Option<(usize, usize)>)> {
    let module = &program.modules[module];
    let mut calls = Vec::new();
    for (declaration, body) in module.declarations.iter().zip(&module.bodies) {
        let Some(body) = body.as_ref().filter(|_| !declaration.test_only) else {
            continue;
        };
        walk_statements(&body.statements, &mut |expr| {
            if let ExprKind::Call { callee, .. } = &expr.kind {
                calls.push((declaration.name.clone(), callee.declaration()));
            }
        });
    }
    calls
}

/// GEN-8 (Spec #390 P1): an `instantiate` declaration requests candidates.
/// It adds no call and no export. Both `countermark` candidates are already
/// concrete, so it leaves nothing to materialize. The program without it
/// has the same declarations and calls.
#[test]
fn instantiate_adds_no_call_or_export() {
    let requested = program(&[("demo.counterfoil.hgl", COUNTERFOIL)]);
    let index = requested.module_index("demo.counterfoil").unwrap();
    let module = &requested.modules[index];
    let declared = |module: &hgl_analyser::Module| -> Vec<(String, bool)> {
        module
            .declarations
            .iter()
            .filter(|declaration| !declaration.test_only)
            .map(|declaration| (declaration.name.clone(), declaration.exported))
            .collect()
    };
    // UNIT-3: nothing is exported, and the request declares nothing.
    assert_eq!(
        declared(module),
        [
            ("countermark".to_string(), false),
            ("countermark".to_string(), false),
            ("countermark".to_string(), false),
            ("posting".to_string(), false),
            ("caption".to_string(), false),
        ]
    );
    assert!(module.instantiation_requests.is_empty());
    let instances = crate::tests::typed(&requested, TEST_CALLABLE_LIMITS);
    for declaration in 0..module.declarations.len() {
        assert!(instances.declared(index, declaration).is_empty());
    }

    // The only calls of the module's candidates are the two written ones:
    // `posting` selects the `str` candidate and `caption` the `bool` one.
    let candidates: Vec<usize> = module
        .declarations
        .iter()
        .enumerate()
        .filter(|(_, d)| d.name == "countermark" && d.kind.candidate().is_some())
        .map(|(position, _)| position)
        .collect();
    let calls = written_calls(&requested, index);
    let own: Vec<_> = calls
        .iter()
        .filter(|(_, callee)| callee.is_some_and(|(module, _)| module == index))
        .cloned()
        .collect();
    assert_eq!(
        own,
        [
            ("posting".to_string(), Some((index, candidates[0]))),
            ("caption".to_string(), Some((index, candidates[1]))),
        ]
    );

    // Without the request, on the same lines: the same declarations and calls.
    assert!(COUNTERFOIL.contains(COUNTERFOIL_REQUEST));
    let unrequested = program(&[(
        "demo.counterfoil.hgl",
        &COUNTERFOIL.replace(COUNTERFOIL_REQUEST, "\n"),
    )]);
    let unrequested_index = unrequested.module_index("demo.counterfoil").unwrap();
    assert_eq!(unrequested_index, index);
    assert_eq!(declared(&unrequested.modules[index]), declared(module));
    assert_eq!(written_calls(&unrequested, index), calls);
}

/// Spec #390 P4, shared with the analyser's test and the native run.
const PACK_SIGNATURES: &str =
    include_str!("../../../hgl_cli/tests/hgraph/fixtures/full/packs/demo.pack_signatures.hgl");

/// GEN-8 and GEN-10 (Spec #390 P4): each call of `manifest` in `docket`
/// asks for its own instance. Its signature has the fixed `serial: i64`,
/// then one concrete parameter for each captured argument, in order, and
/// the result `i64`. Each argument binds the parameter of its own type.
#[test]
fn each_pack_call_has_its_own_concrete_signature() {
    let program = program(&[("demo.pack_signatures.hgl", PACK_SIGNATURES)]);
    let index = program.module_index("demo.pack_signatures").unwrap();
    let manifest = declaration(&program.modules[index], "manifest");
    let instances = crate::tests::typed(&program, TEST_CALLABLE_LIMITS);
    assert_eq!(instances.declared(index, manifest).len(), 2);
    let docket = body(&program, "demo.pack_signatures", "docket");
    let mut signatures = Vec::new();
    walk_statements(&docket.statements, &mut |expr| {
        let ExprKind::Call {
            callee, arguments, ..
        } = &expr.kind
        else {
            return;
        };
        if callee.declaration() != Some((index, manifest)) {
            return;
        }
        let instance = instances
            .find_call(&program, callee, arguments)
            .expect("each call has an instance");
        // Each concrete parameter: the declared parameter it stands for, and its type.
        let parameters: Vec<_> = instance
            .signature
            .parameters
            .iter()
            .enumerate()
            .map(|(slot, parameter)| (instance.original_parameter(slot), parameter.ty.to_string()))
            .collect();
        // Each argument: its pack key, and the type of the concrete parameter it binds.
        let bound: Vec<_> = arguments
            .iter()
            .map(|argument| {
                let slot = instance.parameter(argument).expect("a runtime argument");
                (
                    argument.pack.clone(),
                    instance.signature.parameters[slot].ty.to_string(),
                )
            })
            .collect();
        let result = instance.signature.result.as_ref().map(ToString::to_string);
        signatures.push((parameters, bound, result));
    });
    let typed = |pairs: &[(usize, &str)]| -> Vec<(usize, String)> {
        pairs
            .iter()
            .map(|&(parameter, ty)| (parameter, ty.to_string()))
            .collect()
    };
    let keyed = |pairs: Vec<(Option<PackKey>, &str)>| -> Vec<(Option<PackKey>, String)> {
        pairs
            .into_iter()
            .map(|(key, ty)| (key, ty.to_string()))
            .collect()
    };
    let name = |name: &str| Some(PackKey::Name(name.to_string()));
    assert_eq!(
        signatures,
        [
            // `manifest<str>(10, "oats", sealed: true, bay: 9)`
            (
                typed(&[(0, "i64"), (1, "str"), (2, "bool"), (2, "i64")]),
                keyed(vec![
                    (None, "i64"),
                    (Some(PackKey::Position(0)), "str"),
                    (name("sealed"), "bool"),
                    (name("bay"), "i64"),
                ]),
                Some("i64".to_string()),
            ),
            // `manifest(20, false, "rye", zone: "B")`
            (
                typed(&[(0, "i64"), (1, "bool"), (1, "str"), (2, "str")]),
                keyed(vec![
                    (None, "i64"),
                    (Some(PackKey::Position(0)), "bool"),
                    (Some(PackKey::Position(1)), "str"),
                    (name("zone"), "str"),
                ]),
                Some("i64".to_string()),
            ),
        ]
    );
}

/// GEN-2, FN-17: [`crate::lower`] gives the program it was given and the
/// instances the monomorphisation pass makes under the supplied limits.
#[test]
fn lower_gives_the_program_and_its_instances() {
    let program = crate::tests::program(&[(
        "m.hgl",
        r#"module m

const fn identity<T>(value: T) -> T { return value }

test calls {
    assert identity(1) == 1
    assert identity("a") == "a"
}
"#,
    )]);
    let mut diagnostics = hgl_diagnostics::Diagnostics::new();
    let lowered = crate::lower(&program, TEST_CALLABLE_LIMITS, PASSES, &mut diagnostics);
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    assert!(std::ptr::eq(lowered.program, &program));
    let module = program.module_index("m").expect("fixture module");
    let identity = crate::tests::declaration(&program.modules[module], "identity");
    let alone = crate::tests::typed(&program, TEST_CALLABLE_LIMITS);
    assert_eq!(lowered.instances.declared(module, identity).len(), 2);
    assert_eq!(
        lowered.instances.declared(module, identity).len(),
        alone.declared(module, identity).len()
    );
}

/// FN-17: [`crate::lower`] applies the limits it is given. A call that
/// passes a function makes an instance under generous limits and none
/// under tight ones, which decline it. The declined call drops its
/// arguments, and still says that one returns (CTRL-10): the target
/// reports the limit, and the check of the function's flow holds.
#[test]
fn lower_applies_the_limits_it_is_given() {
    let program = crate::tests::program(&[(
        "m.hgl",
        r#"module m
const fn apply(f: const fn(i64) -> i64, value: i64) -> i64 => f(value)
const fn outer(f: const fn(i64) -> i64, value: i64) -> i64 => apply(f, value)
const fn identity(value: i64) -> i64 => value
const fn first(a: bool, b: bool) -> i64 => if a { outer(identity, if b { return 1 } else { 2 }) } else { 3 }
"#,
    )]);
    let module = program.module_index("m").expect("fixture module");
    let outer = declaration(&program.modules[module], "outer");
    let first = declaration(&program.modules[module], "first");
    // What `first` keeps of its call of `outer`.
    let printed = |lowered: &crate::Lowered| {
        assert!(lowered.functions.get((module, first), None).is_some());
        let text = crate::print::functions(lowered, Some(module));
        let start = text.find("`first`").expect("the function's heading");
        text[start..].to_owned()
    };
    let mut diagnostics = hgl_diagnostics::Diagnostics::new();
    let generous = CallableLimits {
        size: 1000,
        total: usize::MAX,
        depth: 64,
        growth: 4,
    };
    let lowered = crate::lower(&program, generous, PASSES, &mut diagnostics);
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    assert_eq!(lowered.instances.declared(module, outer).len(), 1);
    let text = printed(&lowered);
    assert!(text.contains(" instance `"), "{text}");
    assert!(!text.contains(" exits"), "{text}");
    let lowered = crate::lower(&program, TEST_CALLABLE_LIMITS, PASSES, &mut diagnostics);
    assert!(lowered.instances.declared(module, outer).is_empty());
    let text = printed(&lowered);
    assert!(text.contains(" missing "), "{text}");
    assert!(text.contains(" exits"), "{text}");
}

/// GEN-2 (#1500): each instance of a declaration has a suffix of its own.
/// Where the arguments of two read alike a number is added, that of the
/// instances before it, and one that is taken is passed over.
#[test]
fn instances_whose_arguments_read_alike_are_numbered() {
    let mut suffixes = Suffixes::default();
    let given =
        ["f64", "str", "a_b", "a_b_4", "a_b", "a_b_5", "a_b"].map(|plain| suffixes.add(plain));
    assert_eq!(
        given,
        ["f64", "str", "a_b", "a_b_4", "a_b_5", "a_b_5_5", "a_b_6"]
    );
}

/// EXPR-34.9, GEN-7: specialize both the connection and the comparison
/// of its immutable cast binding with null.
#[test]
fn a_generic_cast_uses_the_instance_input_shape() {
    let program = program(&[(
        "m.hgl",
        r#"module m
abstract struct Shape { name: str }
struct Round : Shape { radius: f64 }
fn probe<T>(x: T) -> bool {
    let r = x as Round
    return r != null
}
fn plain(x: Shape) -> bool => probe<Shape>(x)
fn held(x: atomic<Shape>) -> bool => probe<atomic<Shape>>(x)
"#,
    )]);
    let instances = crate::tests::typed(&program, TEST_CALLABLE_LIMITS);
    for (name, lifted) in [("plain", false), ("held", true)] {
        let (callee, arguments) = call(body(&program, "m", name));
        let instance = instances
            .find_call(&program, callee, arguments)
            .expect(name);
        let hgl_analyser::hir::Stmt::Declare {
            value: Some(cast), ..
        } = &instance.body.statements[0]
        else {
            panic!("expected a cast binding")
        };
        assert!(
            matches!(cast.kind, ExprKind::StructCast { lifted: actual, .. } if actual == lifted)
        );
        let payload = match &cast.ty {
            Type::Atomic(inner) if lifted => inner.as_ref(),
            ty if !lifted => ty,
            ty => panic!("unexpected cast type {ty}"),
        };
        assert!(
            matches!(payload, Type::Nullable(inner) if matches!(inner.as_ref(), Type::Named { name, .. } if name == "Round"))
        );
        let comparison = returned(&instance.body);
        assert_eq!(comparison.is_connection(), lifted);
        assert_eq!(
            matches!(
                comparison.kind,
                ExprKind::CastPresence { present: true, .. }
            ),
            !lifted
        );
    }
}

/// GEN-8, ERR-12, TYPE-8: the required read survives an optional relay. The
/// relay compares two `any?` and `forward` two `any`, for which a program may
/// declare different equality, so each has an instance of its own. The direct
/// optional call, which checks nothing, has a third.
#[test]
fn deferred_comparisons_keep_the_required_box_read() {
    let program = program(&[(
        "m.hgl",
        r#"module m
const fn missing<T>(n: i64 = 70) -> T? => if n == 0 { null } else { missing<T>(n - 1) }
const I: i64? = missing<i64>()
const LIFTED: any? = I
const fn flag<const B: bool>() -> bool => B
const fn forward<const X: any>() -> bool => flag<(X == 1)>()
const fn compare_optional<const X: any?>() -> bool => flag<(X == 1)>()
const fn relay<const X: any>() -> bool => compare_optional<X>()
const fn direct() -> bool => compare_optional<LIFTED>()
const fn required() -> bool => forward<LIFTED>()
const fn relayed() -> bool => relay<LIFTED>()
"#,
    )]);
    let module = program.module_index("m").unwrap();
    let flag = declaration(&program.modules[module], "flag");
    let instances = crate::tests::typed(&program, TEST_CALLABLE_LIMITS);
    let optional = declaration(&program.modules[module], "compare_optional");
    assert_eq!(instances.declared(module, optional).len(), 2);
    let flags = instances.declared(module, flag);
    assert_eq!(flags.len(), 3);
    let mut reads = Vec::new();
    for instance in flags {
        let ExprKind::Binary { left, right, .. } = &returned(&instance.body).kind else {
            panic!("expected a materialized comparison");
        };
        let optional = [left, right]
            .iter()
            .any(|operand| matches!(operand.ty, Type::Nullable(_)));
        reads.push((matches!(left.kind, ExprKind::NullRead { .. }), optional));
    }
    reads.sort();
    assert_eq!(reads, [(false, true), (true, false), (true, true)]);
}

/// MAP-2, FN-8, UNIT-8: the function given to a map takes its own default for
/// an input that the map leaves out. What the default calls has its instance,
/// over a list of a fixed size, one that grows and a dictionary.
#[test]
fn a_default_that_a_map_leaves_out_has_its_instance() {
    for ty in ["list<f64, 2>", "list<f64>", "dict<str, f64>"] {
        let program = program(&[(
            "m.hgl",
            &format!(
                "module m\n\
                 const fn spare<T>() -> i64 => 3\n\
                 fn kept<T>(x: T, tag: i64 = spare<T>()) -> T => x\n\
                 fn entry(xs: {ty}) -> {ty} => map(kept<f64>, xs)\n"
            ),
        )]);
        let module = program.module_index("m").expect("fixture module");
        let spare = declaration(&program.modules[module], "spare");
        let instances = crate::tests::typed(&program, LIMITS);
        assert_eq!(instances.declared(module, spare).len(), 1, "{ty}");
    }
}
