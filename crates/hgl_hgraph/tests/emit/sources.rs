//! Source coroutine emission checks (SOURCE-1, SOURCE-2).

use super::emit;

/// SOURCE-1, SOURCE-2, hgl-compiler#2645: each `yield` builds its
/// `yielded_type_` in a block-scoped local before `co_yield ::std::move(...)`
/// so temporary initializer-list arrays (such as `list<str>` literals) do not
/// live inside the `co_yield` operand, avoiding a GCC 15.2 ICE.
#[test]
fn a_source_yield_binds_its_value_before_co_yield() {
    let emitted = emit(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "\n",
            "struct Basket {\n",
            "    names: list<str>\n",
            "    closed: bool\n",
            "}\n",
            "\n",
            "fn names() -> list<str> {\n",
            "    yield 0s: [\"one\", \"two\"]\n",
            "}\n",
            "\n",
            "fn atomic_names() -> atomic<list<str>> {\n",
            "    yield 0s: [\"one\", \"two\"]\n",
            "}\n",
            "\n",
            "fn basket() -> Basket {\n",
            "    yield 0s: Basket(names: [\"one\", \"two\"], closed: true)\n",
            "}\n",
        ),
    )]);
    assert_eq!(emitted.reported, Vec::<String>::new());
    let unit = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-m.cpp")
        .expect("the module's unit")
        .text;
    assert!(
        !unit.contains("co_yield yielded_type_"),
        "co_yield should not construct yielded_type_ directly:\n{unit}"
    );
    assert_eq!(
        unit.matches("co_yield ::std::move(yielded_);").count(),
        3,
        "{unit}"
    );
    assert!(
        unit.contains(concat!(
            "        {\n",
            "            yielded_type_ yielded_{::hgraph::TimeDelta{0}, ::hglrt::list<::hgraph::Str>{::hgraph::Str{\"one\"}, ::hgraph::Str{\"two\"}}};\n",
            "            co_yield ::std::move(yielded_);\n",
            "        }\n",
        )),
        "{unit}"
    );
    assert!(
        unit.contains(concat!(
            "        {\n",
            "            yielded_type_ yielded_{::hgraph::TimeDelta{0}, ::hgl::m_hgl::m_::Basket_hgl{::hglrt::list<::hgraph::Str>{::hgraph::Str{\"one\"}, ::hgraph::Str{\"two\"}}, true}};\n",
            "            co_yield ::std::move(yielded_);\n",
            "        }\n",
        )),
        "{unit}"
    );
}
