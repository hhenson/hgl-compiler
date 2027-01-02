//! UNIT-8, FN-6, EXPR-2: the defaults of the parameters a temporal or a
//! lifted call leaves out. Each is configuration, evaluated where the graph
//! is built and in the order of the parameters.

use super::emit_with;

/// A temporal call that leaves out `const` parameters (UNIT-8): where
/// more than one default may fail, each is held in the order of the
/// parameters (EXPR-2). Defaults may use their own statement blocks, and
/// lifting binds defaults as configuration where the graph is built (FN-6).
#[test]
fn a_temporal_calls_defaults_are_held_in_order() {
    let emitted = emit_with(
        &[(
            "m.hgl",
            concat!(
                "module m\n",
                "\n",
                "const fn one() -> i64 => 1\n",
                "\n",
                "fn scaled(value: i64, const by: i64 = one(), const plus: i64 = one()) -> i64 {\n",
                "    when { return value * by + plus }\n",
                "}\n",
                "\n",
                "fn twice(value: i64) -> i64 => scaled(value)\n",
                "\n",
                "fn blocky(value: i64, const by: i64 = {\n",
                "    let b = 2\n",
                "    b + 1\n",
                "}) -> i64 {\n",
                "    when { return value * by }\n",
                "}\n",
                "\n",
                "fn with_block(value: i64) -> i64 => blocky(value)\n",
                "\n",
                "const fn add(a: i64, b: i64 = 1) -> i64 => a + b\n",
                "\n",
                "fn lifted_default(value: i64) -> i64 => add(value)\n",
                "\n",
                "test ordered {\n",
                "    assert eval twice(value: [1]) == [2]\n",
                "}\n",
                "\n",
                "test block {\n",
                "    assert eval with_block(value: [1]) == [3]\n",
                "}\n",
                "\n",
                "test lifted {\n",
                "    assert eval lifted_default(value: [1]) == [2]\n",
                "}\n",
            ),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(emitted.blocked("ordered"), None);
    let unit = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-m.cpp")
        .unwrap()
        .text;
    // Both defaults call `one`, and each may fail: each is held, `by`
    // before `plus`, before the wiring function is called.
    let twice = unit
        .split("namespace n_::twice_hgl")
        .nth(1)
        .expect("the graph `twice`");
    assert!(
        twice.contains(
            "const auto argument_00_ = value_hgl;\n        const ::hgraph::Int argument_01_ = ::hgl::m_hgl::m_::one_hgl();\n        const ::hgraph::Int argument_02_ = ::hgl::m_hgl::m_::one_hgl();\n        return ::hgl::m_hgl::m_::w_::scaled_hgl(wiring_, argument_00_, argument_01_, argument_02_);"
        ),
        "{twice}"
    );
    assert_eq!(emitted.blocked("block"), None);
    // The lifting family's (`a_lifted_calls_omitted_defaults_are_configuration`).
    assert_eq!(emitted.blocked("lifted"), None);
    assert!(
        unit.contains("::hgraph::Scalar<\"b\", ::hgraph::Int> b_hgl"),
        "{unit}"
    );
}

/// FN-6: "scalar arguments and omitted defaults bind as configuration": a
/// lifted call that leaves out a parameter gives the node its default as
/// an `hgraph::Scalar`, evaluated where the graph is built (EXPR-14), after the
/// arguments written and in the order of the parameters, each held first
/// where more than one may fail (EXPR-2); one written `T?` with none is
/// null in the node's call (UNIT-8). A statement block runs when its
/// default is evaluated. An eval of a value function binds
/// what it leaves out so too, and holds it before its run's
/// configuration.
#[test]
fn a_lifted_calls_omitted_defaults_are_configuration() {
    let emitted = emit_with(
        &[(
            "m.hgl",
            concat!(
                "module m\n",
                "\n",
                "const fn one() -> i64 => 1\n",
                "\n",
                "const fn summed(a: i64, b: i64 = one(), c: i64 = one(), d: i64? = null, e: i64? = 4) -> i64 {\n",
                "    if d != null || e == null { return a }\n",
                "    return a + b + c + e\n",
                "}\n",
                "\n",
                "fn lifted_twice(value: i64) -> i64 => summed(value)\n",
                "\n",
                "const fn blocky(a: i64, b: i64 = {\n",
                "    let x = 2\n",
                "    x + 1\n",
                "}) -> i64 => a + b\n",
                "\n",
                "fn lifted_block(value: i64) -> i64 => blocky(value)\n",
                "\n",
                "test twice {\n",
                "    assert eval lifted_twice(value: [1]) == [7]\n",
                "}\n",
                "\n",
                "test block {\n",
                "    assert eval lifted_block(value: [1]) == [4]\n",
                "}\n",
                "\n",
                "test evaluated {\n",
                "    assert eval{length: 5us} summed(a: [1, 2]) == [7, 8]\n",
                "}\n",
            ),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(emitted.blocked("twice"), None);
    assert_eq!(emitted.blocked("evaluated"), None);
    let unit = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-m.cpp")
        .unwrap()
        .text;
    let twice = unit
        .split("namespace n_::lifted_twice_hgl")
        .nth(1)
        .expect("the graph `lifted_twice`");
    // FN-3: hold the null default in the same slot as an explicit nullable.
    assert!(
        twice.contains("::hgraph::Scalar<\"b\", ::hgraph::Int> b_hgl, [[maybe_unused]] ::hgraph::Scalar<\"c\", ::hgraph::Int> c_hgl, [[maybe_unused]] ::hgraph::Scalar<\"d\", ::std::optional<::hgraph::Int>> d_hgl, [[maybe_unused]] ::hgraph::Scalar<\"e\", ::std::optional<::hgraph::Int>> e_hgl"),
        "{twice}"
    );
    assert!(
        twice.contains("::hgl::m_hgl::m_::summed_hgl(::hglrt::checked_whole(a_hgl), b_hgl.value(), c_hgl.value(), d_hgl.value(), e_hgl.value())"),
        "{twice}"
    );
    // Each default may fail: each is held, `b` before `c`, after the
    // argument written, before the node is wired.
    assert!(
        twice.contains(
            "const auto argument_00_ = value_hgl;\n        const auto argument_01_ = static_cast<::hgraph::Int>(::hgl::m_hgl::m_::one_hgl());\n        const auto argument_02_ = static_cast<::hgraph::Int>(::hgl::m_hgl::m_::one_hgl());\n        const auto argument_03_ = static_cast<::std::optional<::hgraph::Int>>(::std::nullopt);\n        const auto argument_04_ = static_cast<::std::optional<::hgraph::Int>>(4);\n        return ::hglrt::shared_node<lifted_05_>(wiring_, argument_00_, argument_01_, argument_02_, argument_03_, argument_04_);"
        ),
        "{twice}"
    );
    assert_eq!(emitted.blocked("block"), None);
    // The eval holds the run's configuration, written before the call
    // (RUN-6), and then the defaults, `b` before `c`, and gives them to
    // the node.
    let tests = unit
        .split("void evaluated_hgl()")
        .nth(1)
        .expect("the test `evaluated`");
    let b = tests
        .find("= ::hgl::m_hgl::m_::one_hgl();")
        .expect("`b` held");
    let bounds = tests.find("const auto bounds_").expect("the bounds held");
    assert!(bounds < b, "{tests}");
}

/// FN-6: "scalar arguments and omitted defaults bind as configuration": a
/// lifted call that leaves out a `T?` whose default may fail, a result
/// read as its `T?`, an ordinary nullable-returning value function, or a
/// statement block whose value is nullable, evaluates the default where
/// the graph is built (EXPR-14) and holds the nullable it gives as the
/// node's configuration, an `hgraph::Scalar` of the `std::optional`
/// (FN-1, ERR-6), which the call in the node reads; a failure's null is
/// the held value. An eval of a value function (TST-8) holds the default
/// in its run, as the graph is built, and gives it to the node. A `T?` with
/// no default is still null in the node's call (UNIT-8).
#[test]
fn a_lifted_calls_omitted_nullable_default_that_may_fail_is_configuration() {
    let emitted = emit_with(
        &[(
            "m.hgl",
            concat!(
                "module m\n",
                "\n",
                "const fn attempt() -> result<i64, error> => ok(7)\n",
                "\n",
                "const fn pick(x: i64, y: i64? = attempt()) -> i64 {\n",
                "    if y == null { return x } else { return y }\n",
                "}\n",
                "\n",
                "fn lifted(value: i64) -> i64 => pick(value)\n",
                "\n",
                "const fn maybe_seven() -> i64? => 7\n",
                "\n",
                "const fn chosen(x: i64, y: i64? = maybe_seven()) -> i64 {\n",
                "    if y == null { return x } else { return y }\n",
                "}\n",
                "\n",
                "fn lifted_nullable(value: i64) -> i64 => chosen(value)\n",
                "\n",
                "const fn blocky(a: i64, b: i64? = {\n",
                "    let z: i64? = 7\n",
                "    z\n",
                "}) -> i64 {\n",
                "    if b == null { return a } else { return b }\n",
                "}\n",
                "\n",
                "fn lifted_block(value: i64) -> i64 => blocky(value)\n",
                "\n",
                "test lifted {\n",
                "    assert eval lifted(value: [3]) == [7]\n",
                "}\n",
                "\n",
                "test lifted_nullable {\n",
                "    assert eval lifted_nullable(value: [3]) == [7]\n",
                "}\n",
                "\n",
                "test lifted_block {\n",
                "    assert eval lifted_block(value: [3]) == [7]\n",
                "}\n",
                "\n",
                "test evaluated {\n",
                "    assert eval{length: 5us} pick(x: [3, 4]) == [7, 7]\n",
                "}\n",
            ),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(emitted.blocked("lifted"), None);
    assert_eq!(emitted.blocked("lifted_nullable"), None);
    assert_eq!(emitted.blocked("lifted_block"), None);
    assert_eq!(emitted.blocked("evaluated"), None);
    let unit = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-m.cpp")
        .unwrap()
        .text;
    // The node takes the omitted `y` as configuration, held as the
    // `std::optional` the default gives, and the call in it reads its
    // value.
    assert!(
        unit.contains("::hgraph::Scalar<\"y\", ::std::optional<::hgraph::Int>> y_hgl"),
        "{unit}"
    );
    assert!(
        unit.contains("::hgl::m_hgl::m_::pick_hgl(::hglrt::checked_whole(x_hgl), y_hgl.value())"),
        "{unit}"
    );
    assert!(
        unit.contains("::hgl::m_hgl::m_::chosen_hgl(::hglrt::checked_whole(x_hgl), y_hgl.value())"),
        "{unit}"
    );
    assert!(
        unit.contains("::hgl::m_hgl::m_::blocky_hgl(::hglrt::checked_whole(a_hgl), b_hgl.value())"),
        "{unit}"
    );
    // The default is evaluated where the graph is built: a result read as
    // its `T?` (`result_or_null`), and an ordinary nullable helper called,
    // each given as the node's configuration.
    assert!(
        unit.contains(
            "::hglrt::shared_node<lifted_00_>(wiring_, value_hgl, static_cast<::std::optional<::hgraph::Int>>(::hglrt::result_or_null(::hgl::m_hgl::m_::attempt_hgl())))"
        ),
        "{unit}"
    );
    assert!(
        unit.contains(
            "::hglrt::shared_node<lifted_00_>(wiring_, value_hgl, static_cast<::std::optional<::hgraph::Int>>(::hgl::m_hgl::m_::maybe_seven_hgl()))"
        ),
        "{unit}"
    );
    assert!(
        unit.contains(
            "static_cast<::std::optional<::hgraph::Int>>([&]() -> ::std::optional<::hgraph::Int> {"
        ),
        "{unit}"
    );
    // The eval holds the default in its run, as the graph is built (RUN-4,
    // #2078), and the node ahead of the test is given it.
    let tests = unit
        .split("void evaluated_hgl()")
        .nth(1)
        .expect("the test `evaluated`");
    let held = tests
        .find("const ::std::optional<::hgraph::Int> argument_03_ = ::hglrt::result_or_null(::hgl::m_hgl::m_::attempt_hgl());")
        .expect("the default held");
    let evaluate = tests
        .find("::hglrt::testing::evaluate<::hgraph::Int>")
        .expect("the run");
    assert!(evaluate < held, "{tests}");
    assert!(
        held < tests
            .find("::hglrt::shared_node<lifted_00_")
            .expect("the node wired"),
        "{tests}"
    );
    assert!(
        tests.contains("::hglrt::shared_node<lifted_00_")
            && tests
                .contains("input_02_, static_cast<::std::optional<::hgraph::Int>>(argument_03_)"),
        "{tests}"
    );
}

/// TST-26: a default of a module that a test's call leaves out calls the
/// production candidate, also where a function of the module leaves it out. So
/// does a module constant. The call that the test writes has the test's (TST-1).
#[test]
fn a_default_in_a_test_calls_the_production_candidate() {
    let emitted = emit_with(
        &[(
            "m.hgl",
            concat!(
                "module m\n",
                "\n",
                "operator kind<T>(value: T) -> i64\n",
                "impl const fn kind<T>(value: T) -> i64 => 0\n",
                "const fn taken(k: i64 = kind(7)) -> i64 => k\n",
                "const fn outer() -> i64 => taken()\n",
                "const K: i64 = kind(7)\n",
                "const fn constant(k: i64 = K) -> i64 => k\n",
                "\n",
                "test declares {\n",
                "    impl const fn kind(value: i64) -> i64 => 1\n",
                "    assert taken() == 0\n",
                "    assert outer() == 0\n",
                "    assert constant() == 0\n",
                "    assert taken(kind(7)) == 1\n",
                "}\n",
            ),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(emitted.blocked("declares"), None);
    let unit = emitted.module_cpp("m");
    // The functions as production calls them, and as the test does.
    let candidate = "t_::helpers_00_::c_::i_::kind_i64_hgl_d6_::of_1test_1candidates_1m_1_1hgl(7)";
    let production = "c_::i_::kind_T_hgl_d1_::of_i64_hgl(7)";
    let in_view = |name: &str| format!("i_::{name}_hgl::of_1test_1candidates_1m_1_1hgl");
    let call = |callee: &str, given: &str| {
        format!("::hgl::m_hgl::m_::{callee}(::hgl::m_hgl::m_::{given})")
    };
    let taken = call(&in_view("taken"), production);
    let given = call(&in_view("taken"), candidate);
    super::in_order(
        &unit,
        &[
            &format!("return {};", call("taken_hgl", production)),
            // The constant's initialiser.
            &format!("return ::hgl::m_hgl::m_::{production};"),
            // `outer` in the test's view, and then the test.
            &format!("return {taken};"),
            &format!("({taken}, 0, 0.0, 0.0)"),
            &format!("({}, 0, 0.0, 0.0)", call(&in_view("constant"), "K_hgl()")),
            &format!("({given}, 1, 0.0, 0.0)"),
        ],
    );
}
