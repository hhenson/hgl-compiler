//! FN-3, ERR-15: "A result taken whole in one place and as a nullable in
//! another is one call's" (hgl-compiler#2156). The counts of a run are in
//! `hgl_cli`'s `hgraph/shared_results.rs`. These tests hold what they rest on.

use super::keyed_unit;

const READ: &str = "fn read(r: result<i64, error>, p: i64?) -> i64 { when { return 1 } }\n";

/// The keys that the nodes of `unit` are looked up by, in the order written.
fn keys(unit: &str) -> Vec<&str> {
    unit.lines()
        .filter_map(|line| {
            line.trim()
                .strip_prefix("static constexpr auto specialization = ")
        })
        .collect()
}

/// The call that takes a node's result whole and the one that takes its
/// nullable give the lookup the same configuration, and each a field of what
/// it finds. The node publishes both fields.
#[test]
fn a_node_has_one_configuration_for_both_forms() {
    let unit = keyed_unit(
        &format!(
            "module m\nfn quote(x: i64) -> result<i64, error> {{ when {{ return ok(x) }} }}\n{READ}\
             export fn direct(x: i64) -> i64 => read(quote(x), quote(x))\n"
        ),
        "node",
    );
    let node = "::hglrt::shared_node<::hgl::m_hgl::m_::n_::quote_hgl::impl_>";
    for (field, mode) in [(0, 0), (1, 1), (2, 0)] {
        let wired = format!(
            "::hglrt::field_port<{field}>({node}(wiring_, x_hgl, ::hgraph::Int{{{mode}}}))"
        );
        assert!(unit.contains(&wired), "{wired} not in\n{unit}");
    }
    for call in ["quote_hgl(wiring_", "quote_hgl_result_nullable_(wiring_"] {
        assert!(unit.contains(call), "{call} not in\n{unit}");
    }
    assert!(
        unit.contains("::hglrt::publish(result_out_.field<\"nullable\">()"),
        "{unit}"
    );
}

/// FN-6: two lifted calls that differ in the form taken have one key and one
/// output, a bundle of the two forms.
#[test]
fn a_lifted_call_has_one_key_for_both_forms() {
    let unit = keyed_unit(
        &format!(
            "module m\nconst fn priced(x: i64) -> result<i64, error> => ok(x)\n{READ}\
             export fn direct(x: i64) -> i64 => read(priced(x), priced(x))\n"
        ),
        "lifted",
    );
    let keys = keys(&unit);
    assert_eq!(keys.len(), 2, "{unit}");
    assert_eq!(keys[0], keys[1], "{unit}");
    let output = "::hgraph::Out<::hgraph::UnNamedTSB<::hgraph::Field<\"whole\", ::hgraph::TS<::hglrt::result<::hgraph::Int>>>, ::hgraph::Field<\"nullable\", ::hgraph::TS<::hgraph::Optional<::hgraph::Int>>>>> result_out_";
    assert_eq!(unit.matches(output).count(), 2, "{unit}");
    for field in [0, 1] {
        let wired = format!("::hglrt::field_port<{field}>(::hglrt::shared_node<lifted_");
        assert_eq!(unit.matches(&wired).count(), 1, "{wired} in\n{unit}");
    }
}

/// Two reads of one held result as its nullable have one key. A read that
/// can fail keeps a node of its own, whose place its failure names (ERR-17).
#[test]
fn a_held_result_has_one_key_for_its_nullable() {
    let source = |ty: &str| {
        format!(
            "module m\nexport fn both(r: result<i64, error>) -> i64 {{\n    let a: {ty} = r\n    let b: {ty} = r\n    return tell(a) + tell(b)\n}}\n\
             fn tell(p: {ty}) -> i64 {{ when {{ return 1 }} }}\n"
        )
    };
    let unit = keyed_unit(&source("i64?"), "nullable");
    assert_eq!(
        unit.matches("::hglrt::result_nullable<read_").count(),
        2,
        "{unit}"
    );
    // The bundles of a node and of a lifted call: either publishes the nullable.
    let success = "::hgraph::Field<\"success\", ::hgraph::TS<::hgraph::Int>>, ";
    let bundle = |success: &str| {
        format!(
            "::hgraph::UnNamedTSB<::hgraph::Field<\"whole\", ::hgraph::TS<::hglrt::result<::hgraph::Int>>>, {success}::hgraph::Field<\"nullable\", ::hgraph::TS<::hgraph::Optional<::hgraph::Int>>>>"
        )
    };
    let forms = format!(
        "::std::tuple<{}, {}>>(wiring_, ",
        bundle(success),
        bundle("")
    );
    assert_eq!(unit.matches(&forms).count(), 2, "{forms} in\n{unit}");
    let marked: Vec<_> = unit
        .split("struct read_")
        .skip(1)
        .filter_map(|node| keys(node).first().copied())
        .collect();
    assert_eq!(marked.len(), 2, "{unit}");
    assert_eq!(marked[0], marked[1], "{unit}");

    let unit = keyed_unit(&source("i64"), "value");
    assert_eq!(unit.matches("::hgraph::wire<read_").count(), 2, "{unit}");
}

/// #4585: a saved result given straight to a node that takes the nullable is
/// read as one bound to a `T?` first is. The consumer has no variant that
/// takes the result whole, which would be another node than the one given
/// the nullable by the call.
#[test]
fn a_saved_result_given_to_a_node_has_the_call_s_consumer() {
    let unit = keyed_unit(
        "module m\nfn quote(x: i64) -> result<i64, error> { when { return ok(x) } }\n\
         fn tell(p: i64?) -> i64 { when { return 1 } }\n\
         export fn told(x: i64) -> i64 {\n    let r = quote(x)\n    return tell(quote(x)) + tell(r)\n}\n",
        "argument",
    );
    assert_eq!(
        unit.matches("::hglrt::result_nullable<read_").count(),
        1,
        "{unit}"
    );
    assert_eq!(
        unit.matches("::m_::w_::tell_hgl(wiring_, ").count(),
        2,
        "{unit}"
    );
    assert!(!unit.contains("tell_hgl_read_"), "{unit}");
}

/// The unit of a graph that gives `quote(x)`, of `result<ty, error>`, to the
/// lifted `tell` as a `taken`, from the call and from a saved result.
fn told_by_a_lifted_call(ty: &str, taken: &str, name: &str) -> String {
    let whole = if ty == "Point" { "all_valid(x) " } else { "" };
    keyed_unit(
        &format!(
            "module m\nstruct Point {{ x: i64 }}\n\
             fn quote(x: {ty}) -> result<{ty}, error> {{ when {whole}{{ return ok(x) }} }}\n\
             const fn tell(p: {taken}) -> i64 => 1\n\
             export fn told(x: {ty}) -> i64 {{\n    let r = quote(x)\n    return tell(quote(x)) + tell(r)\n}}\n"
        ),
        name,
    )
}

/// The nodes of `unit` that the lifted calls of `tell` are.
fn tells(unit: &str) -> Vec<&str> {
    unit.split("struct lifted_")
        .skip(1)
        .filter(|node| node.contains(":tell\""))
        .collect()
}

/// #4826: a saved result given to a lifted call that takes the nullable is
/// read ahead of it, so the two lifted nodes have one key and one input.
#[test]
fn a_saved_result_given_to_a_lifted_call_has_the_call_s_consumer() {
    for ty in ["i64", "Point", "list<i64>"] {
        let unit = told_by_a_lifted_call(ty, &format!("{ty}?"), ty);
        let reader = "::hglrt::result_nullable<read_";
        assert_eq!(unit.matches(reader).count(), 1, "{unit}");
        let tells = tells(&unit);
        assert_eq!(tells.len(), 2, "{unit}");
        assert_eq!(keys(tells[0])[0], keys(tells[1])[0], "{unit}");
        for node in tells {
            let eval = node.split("static void eval(").nth(1).unwrap();
            let input = eval.split("InputValidity").next().unwrap();
            // TYPE-9, ERR-15. A nullable struct or list retains its children.
            let schema = match ty {
                "Point" => "::hglrt::null_or<::hgraph::NativeTSB<::hgl::m_hgl::m_::Point_hgl>>",
                "list<i64>" => "::hglrt::null_or<::hgraph::TSL<::hgraph::TS<::hgraph::Int>>>",
                _ => "::hgraph::Optional<::hgraph::Int>",
            };
            assert!(input.contains(schema), "{input} in\n{unit}");
        }
    }
}

/// ERR-15, ERR-17: a read that can fail stays in the lifted node.
#[test]
fn a_saved_result_taken_as_its_value_is_read_by_the_lifted_call() {
    let unit = told_by_a_lifted_call("i64", "i64", "value");
    assert!(!unit.contains("struct read_"), "{unit}");
    let tells = tells(&unit);
    assert_eq!(tells.len(), 2, "{unit}");
    assert_ne!(keys(tells[0])[0], keys(tells[1])[0], "{unit}");
}

/// A nullable tuple that holds a list has no connection here (TYPE-9), so the
/// lifted node reads the saved result itself.
#[test]
fn a_saved_result_with_no_nullable_connection_is_read_by_the_lifted_call() {
    let unit = keyed_unit(
        "module m\nfn quote(x: tuple<list<i64>, bool>) -> result<tuple<list<i64>, bool>, error> { when all_valid(x) { return ok(x) } }\n\
         const fn tell(p: tuple<list<i64>, bool>?) -> i64 => 1\n\
         export fn told(x: tuple<list<i64>, bool>) -> i64 {\n    let r = quote(x)\n    return tell(r)\n}\n",
        "tuple",
    );
    assert!(!unit.contains("struct read_"), "{unit}");
    assert_eq!(tells(&unit).len(), 1, "{unit}");
    assert!(unit.contains("::hglrt::result_or_null("), "{unit}");
}

/// GEN-21h: a bound taken as an `i64?` binds null while it is not valid, so a
/// saved result there does not hold the slice back where the call does not.
#[test]
fn a_saved_slice_bound_is_the_call_s() {
    let unit = keyed_unit(
        "module m\nfn quote(x: i64) -> result<i64, error> { when { return ok(x) } }\n\
         export fn direct(s: str, x: i64) -> str => s[quote(x):]\n\
         export fn saved(s: str, x: i64) -> str {\n    let r = quote(x)\n    return s[r:]\n}\n",
        "slice",
    );
    let slices: Vec<_> = unit.split("struct lifted_").skip(1).collect();
    assert_eq!(slices.len(), 2, "{unit}");
    assert_eq!(keys(slices[0])[0], keys(slices[1])[0], "{unit}");
    let reader = "::hglrt::result_nullable<read_";
    assert_eq!(unit.matches(reader).count(), 1, "{unit}");
}
