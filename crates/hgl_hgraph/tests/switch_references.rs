//! Verify that `hgl_lower::references` and the hgraph `switch_` emitter
//! preserve `REF<S>` on captured inputs that may flow to a `ref` parameter or
//! whole-parameter designation follower across branch boundaries, while
//! leaving plain inputs and ordinary readers unchanged, stopping backward
//! demand at nullable widening (TYPE-14), and keeping a value route when the
//! same input is also projected into a child (CTRL-2, TIME-10, FN-16; core's
//! END-10; #2051), and that a `capture` keeps the designation of an input
//! it gives to a reference input, beside a value route where it also
//! projects one (ERR-7; #2105).

use hgl_analyser::{ParsedFile, analyse};
use hgl_diagnostics::{Diagnostics, render};
use hgl_hgraph::{CALLABLE_LIMITS, transpile_for};
use hgl_lexer::{lex, literal};
use hgl_parser::{Entry, Limits, parse};
use hgl_source::SourceMap;

/// Lexes, parses, analyses, lowers, and emits `files` (plus core), returning
/// every generated module source concatenated for inspection.
fn emit_modules(files: &[(&str, &str)]) -> String {
    emit_checked(files, |_| {})
}

/// Check the lowering decisions on the same program the emitter receives.
fn emit_checked(files: &[(&str, &str)], check: impl FnOnce(&hgl_lower::Lowered)) -> String {
    let mut sources = SourceMap::new();
    let mut diagnostics = Diagnostics::new();
    let mut parsed = Vec::new();
    for &(name, text) in files.iter().chain(hgl_analyser::CORE_FILES.iter()) {
        let file = sources.add(name, text).unwrap();
        let tokens = lex(&sources, file, &mut diagnostics);
        literal::validate_literals(&sources, file, &tokens, &mut diagnostics);
        let tree = parse(
            &sources,
            file,
            &tokens,
            Entry::SourceFile,
            Limits::default(),
            &mut diagnostics,
        );
        parsed.push(ParsedFile::new(file, &tree).with_source(sources.file(file).clone()));
    }
    let program = analyse(&parsed, &mut diagnostics);
    assert!(
        !diagnostics.has_errors(),
        "program rejected:\n{}",
        render::to_string(&sources, &diagnostics)
    );
    let lowered = hgl_lower::lower(
        &program,
        CALLABLE_LIMITS,
        hgl_hgraph::RETURNING_PASSES,
        &mut diagnostics,
    );
    check(&lowered);
    let output = transpile_for(
        &lowered,
        &hgl_hgraph::runtime::provides,
        None,
        &mut diagnostics,
    );
    assert!(
        !diagnostics.has_errors(),
        "emit rejected:\n{}",
        render::to_string(&sources, &diagnostics)
    );
    output
        .files
        .iter()
        .filter(|file| {
            file.path.starts_with("modules/")
                && file.path.ends_with(".cpp")
                && !file.path.starts_with("modules/mod-core")
        })
        .map(|file| file.text.as_str())
        .collect::<Vec<_>>()
        .join("\n")
}

/// Returns the emitted namespace body starting at `marker` up to `}  // namespace w_`,
/// without a graph's second form, which takes designations apart (FN-16).
fn namespace_body<'a>(cpp: &'a str, marker: &str) -> &'a str {
    let whole = whole_namespace_body(cpp, marker);
    whole.find(SPLIT_FORM).map_or(whole, |end| &whole[..end])
}

/// The comment above a graph's `*_refs_` form.
const SPLIT_FORM: &str = ", with separate designations";

/// [`namespace_body`] with a graph's `*_refs_` form.
fn whole_namespace_body<'a>(cpp: &'a str, marker: &str) -> &'a str {
    let start = cpp
        .find(marker)
        .unwrap_or_else(|| panic!("missing namespace {marker} in:\n{cpp}"));
    let end = cpp[start..]
        .find("}  // namespace w_")
        .unwrap_or_else(|| panic!("unterminated namespace {marker}"));
    &cpp[start..start + end]
}

/// Extracts all `inputs_{...};` initializers inside `body`.
fn all_switch_inputs(body: &str) -> Vec<&str> {
    body.match_indices("inputs_{")
        .map(|(at, _)| {
            let end = body[at..]
                .find("};")
                .unwrap_or_else(|| panic!("unterminated inputs_ in:\n{body}"));
            &body[at..at + end + 2]
        })
        .collect()
}

/// Extracts the `inputs_{...};` initializer inside function `fn_name`.
fn switch_inputs_of<'a>(cpp: &'a str, fn_name: &str) -> &'a str {
    let body = namespace_body(cpp, &format!("namespace n_::{fn_name}_hgl\n"));
    let all = all_switch_inputs(body);
    assert_eq!(all.len(), 1, "expected 1 switch in {fn_name}:\n{body}");
    all[0]
}

/// CTRL-2, TIME-10, FN-16 (#2051): direct branch, nested forwarding graphs
/// (including cross-module and generic instances), sink branch, mixed
/// ref/ordinary branches, local alias, return-forwarding graph, higher-order
/// callback, whole-parameter designation follower, `switch`, nested call
/// inside a lifted expression, recursive graph fixed point, `reduce` callback
/// capture, deep `tap(tap(...))`, nullable widening inside an arm, and dual
/// value/reference routes for mixed whole-ref and child projections.
#[test]
fn switch_preserves_reference_inputs_without_breaking_widen_or_projections() {
    let helper = concat!(
        "module review.helper\n",
        "\n",
        "export fn presence(probe: i64, ref x: i64) -> bool {\n",
        "    when modified(probe) { return valid(x) }\n",
        "}\n",
        "\n",
        "export fn cross_inner(show: bool, x: i64, probe: i64) -> bool {\n",
        "    if show { presence(probe, x) }\n",
        "}\n",
    );
    let main = concat!(
        "module review.across\n",
        "use review.helper::{presence, cross_inner}\n",
        "\n",
        "struct Pair {\n",
        "    left: i64\n",
        "    right: i64\n",
        "}\n",
        "\n",
        "const fn invert(flag: bool) -> bool => !flag\n",
        "\n",
        "fn pick(sel: i64, a: i64) -> ref i64 {\n",
        "    inject out\n",
        "    when modified(sel) && valid([]) {\n",
        "        if sel == 1 { return a }\n",
        "        if sel == 2 { invalidate(out) }\n",
        "    }\n",
        "}\n",
        "\n",
        "fn relay_ord(sel: i64, a: i64) -> ref i64 {\n",
        "    inject out\n",
        "    when modified(sel) && valid([]) {\n",
        "        if sel == 1 { return a }\n",
        "        if sel == 2 { invalidate(out) }\n",
        "    }\n",
        "}\n",
        "\n",
        "fn read_ord(probe: i64, x: i64) -> bool {\n",
        "    when modified(probe) && valid([]) { return valid(x) }\n",
        "}\n",
        "\n",
        "fn presence_opt(probe: i64, ref x: i64?) -> bool {\n",
        "    when modified(probe) { return valid(x) }\n",
        "}\n",
        "\n",
        "fn presence_pair(probe: i64, ref p: Pair) -> bool {\n",
        "    when modified(probe) { return valid(p) }\n",
        "}\n",
        "\n",
        "fn presence_t<T>(probe: i64, ref x: T) -> bool {\n",
        "    when modified(probe) { return valid(x) }\n",
        "}\n",
        "\n",
        "fn direct_branch(open: bool, sel: i64, a: i64, probe: i64) -> bool {\n",
        "    let x = pick(sel, a)\n",
        "    if open { presence(probe, x) }\n",
        "}\n",
        "\n",
        "fn ordinary_only(open: bool, a: i64, probe: i64) -> bool {\n",
        "    if open { read_ord(probe, a) }\n",
        "}\n",
        "\n",
        "fn widen_i64(x: i64) -> i64? => x\n",
        "\n",
        "fn route2_visit_branch(open: bool, sel: i64, raw: Pair, probe: i64, const flag: bool) -> i64 {\n",
        "    inject global_state\n",
        "    put(global_state, \"visits\", 0)\n",
        "    let p = pick_pair(sel, raw)\n",
        "    if open { route2(probe, p, if flag { visit_pair(raw) } else { raw }) }\n",
        "}\n",
        "\n",
        "fn mixed_route_list(open: bool, idx: i64, items: list<i64, 3>, probe: i64) -> bool {\n",
        "    if open { presence_list3(probe, items) } else { read_ord(probe, route_list(idx, items)) }\n",
        "}\n",
        "\n",
        "fn pick_pair(sel: i64, p: Pair) -> ref Pair {\n",
        "    inject out\n",
        "    when modified(sel) && valid([]) {\n",
        "        if sel == 1 { return p }\n",
        "        if sel == 2 { invalidate(out) }\n",
        "    }\n",
        "}\n",
        "\n",
        "fn id_pair(p: Pair) -> Pair => p\n",
        "\n",
        "fn rebind_var_in_non_projecting_arm(open: bool, raw: Pair, other: Pair, probe: i64) -> bool {\n",
        "    var p = raw\n",
        "    if open {\n",
        "        let before = presence_pair(probe, p)\n",
        "        p = other\n",
        "        return before && presence_pair(probe, p)\n",
        "    } else {\n",
        "        return read_ord(probe, p.left)\n",
        "    }\n",
        "}\n",
        "\n",
        "fn rebind_var_in_projecting_arm(open: bool, sel: i64, raw: Pair) -> bool {\n",
        "    var p = raw\n",
        "    if open {\n",
        "        let tick = p.left\n",
        "        let before = presence_pair(tick, p)\n",
        "        p = pick_pair(sel, raw)\n",
        "        before && presence_pair(tick, p)\n",
        "    }\n",
        "}\n",
        "\n",
        "fn alias_in_projecting_arm(open: bool, sel: i64, raw: Pair, probe: i64) -> bool {\n",
        "    let p = pick_pair(sel, raw)\n",
        "    if open {\n",
        "        let y = p\n",
        "        presence_pair(probe, y) || read_ord(probe, p.left)\n",
        "    }\n",
        "}\n",
        "\n",
        "fn id_pair_in_projecting_arm(open: bool, sel: i64, raw: Pair, probe: i64) -> bool {\n",
        "    let p = pick_pair(sel, raw)\n",
        "    if open {\n",
        "        let y = id_pair(p)\n",
        "        presence_pair(probe, y) || read_ord(probe, p.left)\n",
        "    }\n",
        "}\n",
        "\n",
        "fn direct_id_pair_in_projecting_arm(open: bool, sel: i64, raw: Pair, probe: i64) -> bool {\n",
        "    let p = pick_pair(sel, raw)\n",
        "    if open {\n",
        "        presence_pair(probe, id_pair(p)) || read_ord(probe, p.left)\n",
        "    }\n",
        "}\n",
        "\n",
        "fn id_pair_project_alias(open: bool, sel: i64, raw: Pair, probe: i64) -> bool {\n",
        "    let p = pick_pair(sel, raw)\n",
        "    if open {\n",
        "        let y = id_pair(p)\n",
        "        presence_pair(probe, y) || read_ord(probe, y.left)\n",
        "    }\n",
        "}\n",
        "\n",
        "fn mixed_list_ref_and_for(open: bool, items: list<i64, 2>, probe: i64) -> bool {\n",
        "    if open {\n",
        "        return presence_list2(probe, items)\n",
        "    } else {\n",
        "        var total = probe - probe\n",
        "        for item in items {\n",
        "            total = total + item\n",
        "        }\n",
        "        return read_ord(probe, total)\n",
        "    }\n",
        "}\n",
        "\n",
        "fn mixed_list_ref_and_comprehension(open: bool, items: list<i64, 2>, probe: i64) -> bool {\n",
        "    if open {\n",
        "        return presence_list2(probe, items)\n",
        "    } else {\n",
        "        let bumped = [for item in items: item + 1]\n",
        "        return read_ord(probe, bumped[0])\n",
        "    }\n",
        "}\n",
        "\n",
        "fn mixed_pair_projection(open: bool, p: Pair, probe: i64) -> bool {\n",
        "    if open { presence_pair(probe, p) } else { read_ord(probe, p.left) }\n",
        "}\n",
        "\n",
        "fn nested_alias_value_only(open: bool, show: bool, p: Pair, probe: i64) -> bool {\n",
        "    if open {\n",
        "        presence_pair(probe, p)\n",
        "    } else {\n",
        "        if show {\n",
        "            let y = p\n",
        "            read_ord(probe, y.left)\n",
        "        }\n",
        "    }\n",
        "}\n",
        "\n",
        "fn assign_dual_to_captured_var(open: bool, sel: i64, raw: Pair, probe: i64) -> bool {\n",
        "    var p = raw\n",
        "    let q = pick_pair(sel, raw)\n",
        "    if open {\n",
        "        p = q\n",
        "        presence_pair(probe, p) || read_ord(probe, q.left)\n",
        "    }\n",
        "}\n",
        "\n",
        "fn record_pair_presence(probe: i64, ref p: Pair) {\n",
        "    inject global_state\n",
        "    when modified(probe) { put(global_state, \"seen_pair\", valid(p)) }\n",
        "}\n",
        "\n",
        "fn first_pair(a: Pair, b: Pair) -> Pair => a\n",
        "\n",
        "fn tap_pair(probe: i64, p: Pair) -> Pair {\n",
        "    record_pair_presence(probe, p)\n",
        "    return p\n",
        "}\n",
        "\n",
        "fn wrap_tap_pair(probe: i64, p: Pair) -> Pair => first_pair(p, tap_pair(probe, p))\n",
        "\n",
        "fn wrap_tap_other(probe: i64, p: Pair, other: Pair) -> Pair => first_pair(p, tap_pair(probe, other))\n",
        "\n",
        "fn wrap_tap_other_in_projecting_arm(open: bool, sel: i64, raw: Pair, probe: i64) -> bool {\n",
        "    let p = pick_pair(sel, raw)\n",
        "    if open {\n",
        "        presence_pair(probe, wrap_tap_other(probe, p, raw)) || read_ord(probe, p.left)\n",
        "    }\n",
        "}\n",
        "\n",
        "fn project_wrap_tap_pair(open: bool, p: Pair, probe: i64) -> bool {\n",
        "    if open { read_ord(probe, wrap_tap_pair(probe, p).left) }\n",
        "}\n",
        "\n",
        "fn project_wrap_tap_id_pair(open: bool, p: Pair, probe: i64) -> bool {\n",
        "    if open { read_ord(probe, wrap_tap_pair(probe, id_pair(p)).left) }\n",
        "}\n",
        "\n",
        "fn project_tap_pair(open: bool, p: Pair, probe: i64) -> bool {\n",
        "    if open { read_ord(probe, tap_pair(probe, p).left) }\n",
        "}\n",
        "\n",
        "fn peek(p: Pair, q: Pair) -> Pair => first_pair(p, tap_pair(p.left, q))\n",
        "\n",
        "fn peek_in_ref_arm(open: bool, sel: i64, raw: Pair, probe: i64) -> bool {\n",
        "    let p = pick_pair(sel, raw)\n",
        "    if open { presence_pair(probe, peek(p, raw)) }\n",
        "}\n",
        "\n",
        "fn choose_pair(const flag: bool, a: Pair, b: Pair) -> Pair => if flag { a } else { b }\n",
        "\n",
        "fn choose_pair_in_projecting_arm(open: bool, sel: i64, raw: Pair, probe: i64, const use_p: bool) -> bool {\n",
        "    let p = pick_pair(sel, raw)\n",
        "    if open {\n",
        "        presence_pair(probe, choose_pair(use_p, p, raw)) || read_ord(probe, p.left)\n",
        "    }\n",
        "}\n",
        "\n",
        "fn choose_pair_let_in_projecting_arm(open: bool, sel: i64, raw: Pair, probe: i64, const use_p: bool) -> bool {\n",
        "    let p = pick_pair(sel, raw)\n",
        "    if open {\n",
        "        let y = choose_pair(use_p, p, raw)\n",
        "        presence_pair(probe, y) || read_ord(probe, p.left)\n",
        "    }\n",
        "}\n",
        "\n",
        "fn choose_pair_if_in_projecting_arm(open: bool, sel: i64, raw: Pair, probe: i64, const pick_choose: bool, const use_p: bool) -> bool {\n",
        "    let p = pick_pair(sel, raw)\n",
        "    if open {\n",
        "        presence_pair(probe, if pick_choose { choose_pair(use_p, p, raw) } else { p }) || read_ord(probe, p.left)\n",
        "    }\n",
        "}\n",
        "\n",
        "fn wrap_tap_in_projecting_arm(open: bool, sel: i64, raw: Pair, probe: i64) -> bool {\n",
        "    let p = pick_pair(sel, raw)\n",
        "    if open {\n",
        "        let _w = wrap_tap_pair(probe, p)\n",
        "        read_ord(probe, p.left)\n",
        "    }\n",
        "}\n",
        "\n",
        "fn same_branch_pair(open: bool, p: Pair, probe: i64) -> bool {\n",
        "    if open {\n",
        "        let a = presence_pair(probe, p)\n",
        "        let b = read_ord(probe, p.left)\n",
        "        a && b\n",
        "    }\n",
        "}\n",
        "\n",
        "fn inner(show: bool, x: i64, probe: i64) -> bool {\n",
        "    if show { presence(probe, x) }\n",
        "}\n",
        "\n",
        "fn through(open: bool, show: bool, x: i64, probe: i64) -> bool {\n",
        "    if open { inner(show, x, probe) }\n",
        "}\n",
        "\n",
        "fn cross_through(open: bool, show: bool, x: i64, probe: i64) -> bool {\n",
        "    if open { cross_inner(show, x, probe) }\n",
        "}\n",
        "\n",
        "fn mixed(open: bool, show: bool, x: i64, probe: i64) -> bool {\n",
        "    if open {\n",
        "        if show { presence(probe, x) } else { read_ord(probe, x) }\n",
        "    }\n",
        "}\n",
        "\n",
        "fn record_presence(probe: i64, ref x: i64) {\n",
        "    inject global_state\n",
        "    when modified(probe) { put(global_state, \"seen\", valid(x)) }\n",
        "}\n",
        "\n",
        "fn sink_branch(open: bool, sel: i64, a: i64, probe: i64) {\n",
        "    let x = pick(sel, a)\n",
        "    if open { record_presence(probe, x) }\n",
        "}\n",
        "\n",
        "fn aliased(open: bool, sel: i64, a: i64, probe: i64) -> bool {\n",
        "    let x = pick(sel, a)\n",
        "    if open {\n",
        "        let y = x\n",
        "        presence(probe, y)\n",
        "    }\n",
        "}\n",
        "\n",
        "fn id_graph(x: i64) -> i64 => x\n",
        "\n",
        "fn via_id(open: bool, sel: i64, a: i64, probe: i64) -> bool {\n",
        "    let x = pick(sel, a)\n",
        "    if open {\n",
        "        let y = id_graph(x)\n",
        "        presence(probe, y)\n",
        "    }\n",
        "}\n",
        "\n",
        "fn lifted_nested_id(open: bool, sel: i64, a: i64, probe: i64) -> bool {\n",
        "    let x = pick(sel, a)\n",
        "    if open { invert(presence(probe, id_graph(x))) }\n",
        "}\n",
        "\n",
        "fn route(const again: bool, a: i64, b: i64, probe: i64) -> bool =>\n",
        "    if again { route(false, b, a, probe) } else { presence(probe, a) }\n",
        "\n",
        "fn via_recursive_route(open: bool, plain: i64, sel: i64, a: i64, probe: i64) -> bool {\n",
        "    let x = pick(sel, a)\n",
        "    if open { route(true, plain, x, probe) }\n",
        "}\n",
        "\n",
        "fn fold_capture(items: list<i64>, x: i64) -> bool =>\n",
        "    reduce(fn(acc: bool, m: i64) => presence(m, x), items, false)\n",
        "\n",
        "fn via_fold(open: bool, items: list<i64>, sel: i64, a: i64) -> bool {\n",
        "    let x = pick(sel, a)\n",
        "    if open { fold_capture(items, x) }\n",
        "}\n",
        "\n",
        "fn tap(x: i64) -> i64 {\n",
        "    record_presence(x, x)\n",
        "    return x\n",
        "}\n",
        "\n",
        "fn deep_tap(open: bool, sel: i64, a: i64, probe: i64) -> bool {\n",
        "    let x = pick(sel, a)\n",
        "    if open {\n",
        "        presence(probe, tap(tap(tap(tap(tap(tap(tap(tap(tap(tap(tap(tap(tap(tap(tap(tap(tap(tap(tap(tap(x)))))))))))))))))))))\n",
        "    }\n",
        "}\n",
        "\n",
        "fn via_relay_ord(open: bool, sel: i64, sel2: i64, a: i64, probe: i64) -> bool {\n",
        "    let x = pick(sel, a)\n",
        "    if open {\n",
        "        let y = relay_ord(sel2, x)\n",
        "        presence(probe, y)\n",
        "    }\n",
        "}\n",
        "\n",
        "fn by_switch(mode: i64, sel: i64, a: i64, probe: i64) -> bool {\n",
        "    let x = pick(sel, a)\n",
        "    switch mode {\n",
        "        case 1: return presence(probe, x)\n",
        "        default: return false\n",
        "    }\n",
        "}\n",
        "\n",
        "fn gen_inner<T>(show: bool, x: T, probe: i64) -> bool {\n",
        "    if show { presence_t(probe, x) }\n",
        "}\n",
        "\n",
        "fn gen_through<T>(open: bool, show: bool, x: T, probe: i64) -> bool {\n",
        "    if open { gen_inner(show, x, probe) }\n",
        "}\n",
        "\n",
        "fn gen_nested(open: bool, show: bool, sel: i64, a: i64, probe: i64) -> bool =>\n",
        "    gen_through(open, show, pick(sel, a), probe)\n",
        "\n",
        "fn call_it(f: fn(i64) -> bool, probe: i64) -> bool => f(probe)\n",
        "\n",
        "fn via_hof(open: bool, sel: i64, a: i64, probe: i64) -> bool {\n",
        "    let x = pick(sel, a)\n",
        "    if open { call_it(fn(p) => presence(p, x), probe) }\n",
        "}\n",
    );
    // UNIT-10. This emitter test imports presence from the helper.
    // The SDK fixture defines it in review.across itself.
    let widened =
        include_str!("../../hgl_cli/tests/hgraph/fixtures/full/branches/review.across.widened.hgl")
            .replacen('\n', "\nuse review.helper::{presence}\n", 1);
    let cpp = emit_modules(&[
        ("review.helper.hgl", helper),
        ("review.across.hgl", main),
        ("review.across.widened.hgl", &widened),
    ]);

    assert_eq!(
        switch_inputs_of(&cpp, "direct_branch"),
        "inputs_{probe_hgl.erased(), ::hglrt::designated(wiring_, x_hgl).as<::hgraph::REF<::hgraph::TS<::hgraph::Int>>>().erased()};"
    );
    assert_eq!(
        switch_inputs_of(&cpp, "ordinary_only"),
        "inputs_{a_hgl.erased(), probe_hgl.erased()};"
    );
    // TYPE-14: widening inside the branch (direct, via helper return, or via
    // binding) leaves plain `x: i64` as `TS<Int>`.
    assert_eq!(
        switch_inputs_of(&cpp, "plain_widened_inside"),
        "inputs_{x_hgl.erased(), probe_hgl.erased()};"
    );
    assert_eq!(
        switch_inputs_of(&cpp, "plain_widened_call"),
        "inputs_{x_hgl.erased(), probe_hgl.erased()};"
    );
    assert_eq!(
        switch_inputs_of(&cpp, "plain_widened_let"),
        "inputs_{x_hgl.erased(), probe_hgl.erased()};"
    );
    // Mixed whole-ref and widened arm keeps a value slot beside the ref slot.
    let mixed_widen_inputs = switch_inputs_of(&cpp, "mixed_plain_and_widened");
    assert!(
        mixed_widen_inputs.contains("x_hgl.erased()")
            && mixed_widen_inputs
                .contains(".as<::hgraph::REF<::hgraph::TS<::hgraph::Int>>>().erased()")
            && mixed_widen_inputs.contains("probe_hgl.erased()"),
        "mixed_plain_and_widened: {mixed_widen_inputs}"
    );
    // FN-16, TIME-10: nodes that both take a `ref` parameter whole and follow
    // a non-whole child (`Position` or `Field`) keep dual routes and call the
    // generated `*_refs_` helper with value and `REF` ports supplied separately.
    let route_list_body = namespace_body(&cpp, "namespace n_::route_list_branch_hgl\n");
    let route_list_inputs = all_switch_inputs(route_list_body);
    assert_eq!(route_list_inputs.len(), 1, "{route_list_body}");
    assert!(
        route_list_inputs[0].contains("items_hgl.erased()")
            && route_list_inputs[0].contains(".as<::hgraph::REF<")
            && route_list_body.contains("route_list_hgl_refs_(wiring_, idx_hgl, items_hgl, ref_"),
        "route_list_branch:\n{route_list_body}"
    );
    let mixed_route_inputs = switch_inputs_of(&cpp, "mixed_route_list");
    assert!(
        mixed_route_inputs.contains("items_hgl.erased()")
            && mixed_route_inputs.contains(".as<::hgraph::REF<"),
        "mixed_route_list: {mixed_route_inputs}"
    );
    let route_pair_body = namespace_body(&cpp, "namespace n_::route_pair_branch_hgl\n");
    let route_pair_inputs = all_switch_inputs(route_pair_body);
    assert_eq!(route_pair_inputs.len(), 1, "{route_pair_body}");
    assert!(
        route_pair_inputs[0].contains("p_hgl.erased()")
            && route_pair_inputs[0].contains(".as<::hgraph::REF<")
            && route_pair_body
                .contains("route_pair_hgl_refs_(wiring_, probe_hgl, p_hgl, fallback_hgl, ref_"),
        "route_pair_branch:\n{route_pair_body}"
    );
    // CTRL-1, CTRL-13, FN-16, TIME-10: wiring-time choice carries both value
    // and reference ports in a `std::pair` held once into the split helper.
    let route_choice_body = namespace_body(&cpp, "namespace n_::route_pair_choice_hgl\n");
    assert!(
        route_choice_body.contains("::std::pair<")
            && route_choice_body.contains("choice_")
            && route_choice_body.contains(".first, fallback_hgl, ")
            && route_choice_body.contains(".second"),
        "route_pair_choice:\n{route_choice_body}"
    );
    // EXPR-7, FN-16: projecting a wiring-time `Pair` choice discards the
    // choice's `Pair` reference port so `presence` receives the `i64` field.
    let proj_choice_body = namespace_body(&cpp, "namespace n_::project_choice_in_branch_hgl\n");
    assert!(
        proj_choice_body.contains("field_port<0>(choice_")
            && proj_choice_body.contains(".first)")
            && !proj_choice_body.contains("ref_temp_")
            && !proj_choice_body.contains("presence_hgl(wiring_, probe_hgl, choice_"),
        "project_choice_in_branch:\n{proj_choice_body}"
    );
    // EXPR-2, FN-9: non-trivial split argument is held once (`choice_` or
    // `argument_`) so `visit_pair_hgl` is never evaluated twice.
    let route2_visit_body = namespace_body(&cpp, "namespace n_::route2_visit_branch_hgl\n");
    assert!(
        (route2_visit_body.contains("const auto choice_")
            || route2_visit_body.contains("const auto argument_"))
            && route2_visit_body.matches("visit_pair_hgl(").count() == 1
            && route2_visit_body.contains("route2_hgl_refs_("),
        "route2_visit_branch:\n{route2_visit_body}"
    );
    // EXPR-2, TIME-10: unchanged return is tracked separately from sibling
    // demand, so `wrap_tap_other` keeps `p` on the value route while forwarding
    // `p`'s ref route to `presence_pair`.
    let wrap_other_body =
        namespace_body(&cpp, "namespace n_::wrap_tap_other_in_projecting_arm_hgl\n");
    assert!(
        wrap_other_body.contains("wrap_tap_other_hgl(wiring_, probe_hgl, p_hgl, raw_hgl)")
            && wrap_other_body.contains("presence_pair_hgl(wiring_, probe_hgl, ref_"),
        "wrap_tap_other_in_projecting_arm:\n{wrap_other_body}"
    );
    // EXPR-2, EXPR-7, TYPE-9, FN-16: `wrap_tap_pair` runs once with the `REF`
    // route while projecting its unchanged result uses the value port `p_hgl`.
    let proj_wrap_body = namespace_body(&cpp, "namespace n_::project_wrap_tap_pair_hgl\n");
    assert!(
        proj_wrap_body.contains("wrap_tap_pair_hgl(wiring_, probe_hgl, ref_")
            && proj_wrap_body.contains("static_cast<void>(port_")
            && proj_wrap_body.contains(" = p_hgl;")
            && proj_wrap_body.contains("field_port<0>("),
        "project_wrap_tap_pair:\n{proj_wrap_body}"
    );
    // EXPR-2, EXPR-7, TYPE-9, FN-16: `id_pair(p)` keeps its value port even
    // when an outer wrapper (`wrap_tap_pair`) demands `REF`.
    let proj_wrap_id_body = namespace_body(&cpp, "namespace n_::project_wrap_tap_id_pair_hgl\n");
    assert!(
        proj_wrap_id_body.contains("id_pair_hgl(wiring_, p_hgl)")
            && proj_wrap_id_body.contains("wrap_tap_pair_hgl(wiring_, probe_hgl, ref_temp_")
            && proj_wrap_id_body.contains("static_cast<void>(port_")
            && proj_wrap_id_body.contains("field_port<0>("),
        "project_wrap_tap_id_pair:\n{proj_wrap_id_body}"
    );
    // EXPR-2, EXPR-7, TYPE-9, FN-16: `tap_pair` returns `p` unchanged across
    // its standalone sink statement, so projection keeps `p_hgl`.
    let proj_tap_body = namespace_body(&cpp, "namespace n_::project_tap_pair_hgl\n");
    assert!(
        proj_tap_body.contains("tap_pair_hgl(wiring_, probe_hgl, ref_")
            && proj_tap_body.contains("static_cast<void>(port_")
            && proj_tap_body.contains(" = p_hgl;")
            && proj_tap_body.contains("field_port<0>("),
        "project_tap_pair:\n{proj_tap_body}"
    );
    // EXPR-7, FN-16, TIME-10: `peek` projects `p.left` internally, so it keeps
    // `p_hgl` while forwarding `p`'s `REF` route to `presence_pair`.
    let peek_body = namespace_body(&cpp, "namespace n_::peek_in_ref_arm_hgl\n");
    assert!(
        peek_body.contains("peek_hgl(wiring_, p_hgl, raw_hgl)")
            && peek_body.contains("presence_pair_hgl(wiring_, probe_hgl, ref_"),
        "peek_in_ref_arm:\n{peek_body}"
    );
    // CTRL-1, CTRL-2, TIME-10, END-10: caller `ref` demand propagates into
    // forwarding graph parameters that may be returned through an `if`.
    let choose_body = namespace_body(&cpp, "namespace n_::choose_pair_in_projecting_arm_hgl\n");
    assert!(
        choose_body.contains("choose_pair_hgl(wiring_, use_p_hgl.value(), ref_"),
        "choose_pair_in_projecting_arm:\n{choose_body}"
    );
    // CTRL-1, CTRL-2, TIME-10, END-10: downstream `ref` demand propagates into
    // a ref-only `let` binding and across wiring-time `if` arms.
    let choose_let_body = namespace_body(
        &cpp,
        "namespace n_::choose_pair_let_in_projecting_arm_hgl\n",
    );
    assert!(
        choose_let_body.contains("choose_pair_hgl(wiring_, use_p_hgl.value(), ref_"),
        "choose_pair_let_in_projecting_arm:\n{choose_let_body}"
    );
    let choose_if_body =
        namespace_body(&cpp, "namespace n_::choose_pair_if_in_projecting_arm_hgl\n");
    assert!(
        choose_if_body.contains("choose_pair_hgl(wiring_, use_p_hgl.value(), ref_"),
        "choose_pair_if_in_projecting_arm:\n{choose_if_body}"
    );
    // CTRL-14: captured `var` bound to the ref route stays mutable.
    let rebind_non_proj_body =
        namespace_body(&cpp, "namespace n_::rebind_var_in_non_projecting_arm_hgl\n");
    assert!(
        rebind_non_proj_body.lines().any(|line| {
            line.contains("[[maybe_unused]] ::hgraph::Port<") && line.contains("p_hgl = ref_")
        }) && rebind_non_proj_body.contains("p_hgl = other_hgl;"),
        "expected mutable p_hgl binding:\n{rebind_non_proj_body}"
    );
    // CTRL-14, TIME-10: rebinding a dual-routed `var` updates its ref route.
    let rebind_proj_body = namespace_body(&cpp, "namespace n_::rebind_var_in_projecting_arm_hgl\n");
    assert!(
        rebind_proj_body.contains("p_hgl = ") && rebind_proj_body.contains(" = p_hgl;"),
        "expected ref-route update after rebinding p_hgl:\n{rebind_proj_body}"
    );
    // CTRL-2, TIME-10, FN-16: aliases and pure forwarding calls propagate the ref route.
    for name in [
        "alias_in_projecting_arm",
        "id_pair_in_projecting_arm",
        "id_pair_project_alias",
    ] {
        let body = namespace_body(&cpp, &format!("namespace n_::{name}_hgl\n"));
        assert!(
            body.contains("ref_alias_")
                && body.contains("presence_pair_hgl(wiring_, probe_hgl, ref_alias_"),
            "{name}: expected ref_alias_ passed to presence_pair_hgl:\n{body}"
        );
    }
    let direct_id_body =
        namespace_body(&cpp, "namespace n_::direct_id_pair_in_projecting_arm_hgl\n");
    assert!(
        direct_id_body.contains("ref_temp_")
            && direct_id_body.contains("presence_pair_hgl(wiring_, probe_hgl, ref_temp_"),
        "direct_id_pair_in_projecting_arm:\n{direct_id_body}"
    );
    // CTRL-2: nested child `compose` starts with empty `ref_ports`, so a
    // value-only inner arm never reads an undeclared outer `ref_` parameter.
    let nested_alias_body = namespace_body(&cpp, "namespace n_::nested_alias_value_only_hgl\n");
    assert!(
        !nested_alias_body.contains("ref_alias_"),
        "expected value-only inner alias not to emit ref_alias_:\n{nested_alias_body}"
    );
    // CTRL-14, TIME-10: assigning a dual-routed local to a captured `var`
    // mirrors and preserves the RHS reference route.
    let assign_dual_body = namespace_body(&cpp, "namespace n_::assign_dual_to_captured_var_hgl\n");
    assert!(
        assign_dual_body.contains("ref_alias_")
            && assign_dual_body.contains(" = ref_")
            && assign_dual_body.contains("presence_pair_hgl(wiring_, probe_hgl, ref_alias_"),
        "expected assign_dual_to_captured_var to preserve RHS ref:\n{assign_dual_body}"
    );
    // EXPR-2, TIME-10: pure-return check rejects a wrapper whose sibling
    // argument has internal `ref` demand, so the wrapper receives the ref route.
    let wrap_tap_body = namespace_body(&cpp, "namespace n_::wrap_tap_in_projecting_arm_hgl\n");
    assert!(
        wrap_tap_body.contains("wrap_tap_pair_hgl(wiring_, probe_hgl, ref_"),
        "expected wrap_tap_pair_hgl to receive ref route:\n{wrap_tap_body}"
    );
    // CTRL-15: fixed-list loop and comprehension keep a value slot beside the ref slot.
    for name in ["mixed_list_ref_and_for", "mixed_list_ref_and_comprehension"] {
        let inputs = switch_inputs_of(&cpp, name);
        assert!(
            inputs.contains("items_hgl.erased()") && inputs.contains(".as<::hgraph::REF<"),
            "{name}: {inputs}"
        );
    }
    // Mixed whole-ref and child projection keeps a value slot beside the ref slot.
    let mixed_pair_body = namespace_body(&cpp, "namespace n_::mixed_pair_projection_hgl\n");
    let mixed_pair_inputs = all_switch_inputs(mixed_pair_body);
    assert_eq!(mixed_pair_inputs.len(), 1, "{mixed_pair_body}");
    assert!(
        mixed_pair_inputs[0].contains("p_hgl.erased()")
            && mixed_pair_inputs[0].contains(".as<::hgraph::REF<")
            && mixed_pair_inputs[0].contains("probe_hgl.erased()"),
        "{}",
        mixed_pair_inputs[0]
    );
    assert!(
        mixed_pair_body.contains("const ::hgraph::Port<")
            && mixed_pair_body.contains("p_hgl = ref_"),
        "expected non-projecting branch to bind p_hgl to ref route:\n{mixed_pair_body}"
    );
    // Same branch doing both `presence_pair(probe, p)` and `read_ord(probe, p.left)`.
    let same_pair_body = namespace_body(&cpp, "namespace n_::same_branch_pair_hgl\n");
    let same_pair_inputs = all_switch_inputs(same_pair_body);
    assert_eq!(same_pair_inputs.len(), 1, "{same_pair_body}");
    assert!(
        same_pair_inputs[0].contains("p_hgl.erased()")
            && same_pair_inputs[0].contains(".as<::hgraph::REF<"),
        "{}",
        same_pair_inputs[0]
    );
    assert!(
        same_pair_body.contains("presence_pair_hgl(wiring_, probe_hgl, ref_"),
        "expected direct ref call to use ref route:\n{same_pair_body}"
    );
    assert!(
        same_pair_body.contains("field_port<0>(p_hgl)"),
        "expected projection to use value route:\n{same_pair_body}"
    );

    assert_eq!(
        switch_inputs_of(&cpp, "through"),
        "inputs_{show_hgl.erased(), ::hglrt::designated(wiring_, x_hgl).as<::hgraph::REF<::hgraph::TS<::hgraph::Int>>>().erased(), probe_hgl.erased()};"
    );
    assert_eq!(
        switch_inputs_of(&cpp, "inner"),
        "inputs_{::hglrt::designated(wiring_, x_hgl).as<::hgraph::REF<::hgraph::TS<::hgraph::Int>>>().erased(), probe_hgl.erased()};"
    );

    let cross_outer = switch_inputs_of(&cpp, "cross_through");
    assert!(
        cross_outer.contains("::hglrt::designated(wiring_, x_hgl).as<::hgraph::REF<::hgraph::TS<::hgraph::Int>>>().erased()")
            && cross_outer.contains("show_hgl.erased()")
            && cross_outer.contains("probe_hgl.erased()"),
        "{cross_outer}"
    );
    let cross_inner = switch_inputs_of(&cpp, "cross_inner");
    assert!(
        cross_inner.contains("::hglrt::designated(wiring_, x_hgl).as<::hgraph::REF<::hgraph::TS<::hgraph::Int>>>().erased()")
            && cross_inner.contains("probe_hgl.erased()"),
        "{cross_inner}"
    );

    let mixed_body = namespace_body(&cpp, "namespace n_::mixed_hgl\n");
    let mixed_inputs = all_switch_inputs(mixed_body);
    assert_eq!(mixed_inputs.len(), 2, "{mixed_body}");
    // CTRL-13: one inner arm is an ordinary reader, so each switch takes the
    // value beside the designation, which has a port of its own.
    for inputs in &mixed_inputs {
        assert!(
            inputs.contains("x_hgl.erased()")
                && inputs.contains("::hglrt::designated(wiring_, ref_")
                && inputs.contains(".as<::hgraph::REF<::hgraph::TS<::hgraph::Int>>>().erased()")
                && inputs.contains("probe_hgl.erased()"),
            "{inputs}"
        );
    }
    assert!(
        mixed_inputs.iter().any(|i| i.contains("show_hgl.erased()")),
        "{mixed_inputs:?}"
    );

    for name in [
        "sink_branch",
        "aliased",
        "via_id",
        "lifted_nested_id",
        "via_recursive_route",
        "via_relay_ord",
        "by_switch",
        "via_hof",
    ] {
        let inputs = switch_inputs_of(&cpp, name);
        assert!(
            inputs.contains("::hglrt::designated(wiring_, x_hgl).as<::hgraph::REF<::hgraph::TS<::hgraph::Int>>>().erased()")
                && inputs.contains("probe_hgl.erased()"),
            "{name}: {inputs}"
        );
    }

    // CTRL-13: `tap` gives its parameter to a `ref` reader and an ordinary one.
    let tapped = switch_inputs_of(&cpp, "deep_tap");
    assert!(
        tapped.contains("x_hgl.erased()")
            && tapped.contains("::hglrt::designated(wiring_, ref_")
            && tapped.contains("probe_hgl.erased()"),
        "{tapped}"
    );

    let fold_inputs = switch_inputs_of(&cpp, "via_fold");
    assert!(
        fold_inputs.contains("::hglrt::designated(wiring_, x_hgl).as<::hgraph::REF<::hgraph::TS<::hgraph::Int>>>().erased()")
            && fold_inputs.contains("items_hgl.erased()"),
        "via_fold: {fold_inputs}"
    );

    // Bound each generic instance search to its own `n_::i_::...` namespace.
    let gen_through_body = namespace_body(&cpp, "namespace n_::i_::gen_through_hgl::");
    let gen_through_inputs = all_switch_inputs(gen_through_body);
    assert_eq!(gen_through_inputs.len(), 1, "{gen_through_body}");
    assert!(
        gen_through_inputs[0]
            .contains("::hglrt::designated(wiring_, x_hgl).as<::hgraph::REF<::hgraph::TS<::hgraph::Int>>>().erased()")
            && gen_through_inputs[0].contains("show_hgl.erased()")
            && gen_through_inputs[0].contains("probe_hgl.erased()"),
        "gen_through instance: {}",
        gen_through_inputs[0]
    );

    let gen_inner_body = namespace_body(&cpp, "namespace n_::i_::gen_inner_hgl::");
    let gen_inner_inputs = all_switch_inputs(gen_inner_body);
    assert_eq!(gen_inner_inputs.len(), 1, "{gen_inner_body}");
    assert!(
        gen_inner_inputs[0]
            .contains("::hglrt::designated(wiring_, x_hgl).as<::hgraph::REF<::hgraph::TS<::hgraph::Int>>>().erased()")
            && gen_inner_inputs[0].contains("probe_hgl.erased()"),
        "gen_inner instance: {}",
        gen_inner_inputs[0]
    );
}

fn route_body(name: &str) -> &'static str {
    // The route tests share the same immutable translation of the SDK fixture.
    static CPP: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    let cpp = CPP.get_or_init(|| {
        emit_modules(&[(
            "review.routes.hgl",
            include_str!("../../hgl_cli/tests/hgraph/fixtures/branches/review.routes.hgl"),
        )])
    });
    namespace_body(cpp, &format!("namespace n_::{name}_hgl\n"))
}

/// Follow the copies feeding a child projection, independent of temp numbering.
fn projected_source<'a>(body: &'a str, projection: &str) -> &'a str {
    let (before, arguments) = body.split_once(projection).expect("child projection");
    let mut source = arguments.split([',', ')']).next().unwrap();
    for line in before.lines().rev() {
        if let Some((binding, value)) = line.trim().split_once(" = ")
            && binding.split_whitespace().last() == Some(source)
        {
            source = value.trim_end_matches(';');
        }
    }
    source
}

/// The call whose value route `port` is: the call itself, or the `*_refs_`
/// call whose pair's `.first` it takes (FN-16).
fn value_route<'a>(body: &'a str, port: &'a str) -> &'a str {
    let Some(routes) = port.strip_suffix(".first") else {
        return port;
    };
    body.lines()
        .find_map(|line| {
            let (binding, value) = line.trim().split_once(" = ")?;
            (binding.split_whitespace().last() == Some(routes)).then(|| value.trim_end_matches(';'))
        })
        .unwrap_or(port)
}

// CTRL-5, CTRL-14, EXPR-2: even a sibling argument can return from the graph.
#[test]
fn project_actual_call_result_after_nested_return() {
    let body = route_body("project_return");
    assert!(
        projected_source(body, "::hglrt::field_port<0>(").contains("::tap_or_return_hgl(wiring_"),
        "{body}"
    );
}

// EXPR-2, EXPR-7, TYPE-9, FN-16: both sinks run once, projection uses p.
#[test]
fn project_value_through_two_reference_consumers() {
    let body = route_body("project_nested");
    assert!(
        projected_source(body, "::hglrt::field_port<0>(") == "p_hgl"
            && body
                .matches("::tap_pair_hgl(wiring_, probe_hgl, ref_")
                .count()
                == 1
            && body
                .matches("::wrap_tap_pair_hgl(wiring_, probe_hgl, ref_")
                .count()
                == 1,
        "{body}"
    );
}

// CTRL-1, CTRL-13, EXPR-7: projection flows through the wiring-time arm
// tail. The choice keeps its structural inputs and, as `y` also has a
// reference reader, returns the selected designation beside them (#2105).
#[test]
fn wiring_choice_inherits_enclosing_projection() {
    let body = route_body("project_choice");
    assert!(
        body.contains("choose_pair_hgl_refs_(wiring_, flag_hgl.value(), p_hgl, q_hgl, ref_"),
        "{body}"
    );
}

// CTRL-4, CTRL-14, TIME-10, END-10: an output expression is the only ref reader.
#[test]
fn multi_output_branch_propagates_reference_demand() {
    let body = route_body("two_outputs");
    assert!(
        body.contains("using outputs_ =")
            && body.contains("choose_pair_hgl(wiring_, use_p_hgl.value(), ref_"),
        "{body}"
    );
}

// CTRL-1, CTRL-13, EXPR-2, EXPR-7, TYPE-9: a projected choice keeps
// structural inputs even through taps that observe the selected reference.
#[test]
fn projection_reaches_choice_through_sink_calls() {
    for name in ["project_tapped_choice", "project_direct"] {
        let body = route_body(name);
        assert_eq!(body.matches("::tap_pair_hgl(wiring_").count(), 1, "{body}");
        assert_eq!(body.matches("::choose_pair_hgl").count(), 1, "{body}");
        // The structural inputs, with the designations where the branch has
        // them (#2105).
        assert!(
            body.contains("choose_pair_hgl(wiring_, flag_hgl.value(), p_hgl, q_hgl)")
                || body.contains(
                    "choose_pair_hgl_refs_(wiring_, flag_hgl.value(), p_hgl, q_hgl, ref_"
                ),
            "{body}"
        );
    }
}

// CTRL-2, CTRL-15, EXPR-17, TIME-10, FN-16: follow the held source of
// element_port back to the choice; its arguments must be structural ports.
#[test]
fn fixed_list_iteration_projects_the_source() {
    let failures: Vec<_> = ["project_for", "project_comprehension"]
        .into_iter()
        .map(|name| {
            let body = route_body(name);
            (
                name,
                value_route(body, projected_source(body, "::hglrt::element_port(")),
            )
        })
        .filter(|(_, port)| {
            // FN-16 (#2105): with both designations to hand, the choice is the
            // `*_refs_` form, and the source is the value route of its pair.
            !port.contains(
                "choose_list_hgl(wiring_, flag_hgl.value(), probe_hgl, items_hgl, other_hgl)",
            ) && !port.contains(
                "choose_list_hgl_refs_(wiring_, flag_hgl.value(), probe_hgl, items_hgl, other_hgl, ref_",
            )
        })
        .collect();
    assert!(failures.is_empty(), "iteration sources: {failures:?}");
}

// FN-16, TIME-10, END-10: a projection on a sibling use of p does not
// force the selected argument onto the value route for a ref-only tap.
#[test]
fn reference_only_choice_through_sink_keeps_designation() {
    // The tap itself requires a designation even if its result is unused.
    for name in ["read_tapped_choice", "tap_only"] {
        let body = route_body(name);
        assert!(
            body.contains("choose_pair_hgl(wiring_, flag_hgl.value(), ref_"),
            "{body}"
        );
    }
}

// EXPR-3, CTRL-14, TIME-10, END-10: a projection before or after a whole
// assignment cannot change the designation read from a different binding.
#[test]
fn reference_demand_follows_the_reaching_write() {
    for name in ["read_before_rebind", "project_before_rebind"] {
        let body = route_body(name);
        assert!(
            body.contains("choose_pair_hgl(wiring_, flag_hgl.value(), ref_"),
            "{body}"
        );
    }
}

// EXPR-3, EXPR-7, CTRL-14: the RHS reads the old z. Two assignments
// of the same local can require different routes through the same call.
#[test]
fn consecutive_writes_have_independent_routes() {
    let body = route_body("rebind_twice");
    let choices: Vec<_> = body
        .lines()
        .filter(|line| line.contains("::choose_pair_hgl"))
        .collect();
    assert_eq!(choices.len(), 2, "{body}");
    assert!(choices[0].contains("flag_hgl.value(), ref_"), "{body}");
    // The second keeps its structural inputs and returns the designation
    // the tap reads beside them (#2105).
    assert!(
        choices[1]
            .contains("choose_pair_hgl_refs_(wiring_, flag_hgl.value(), p_hgl, raw_hgl, ref_"),
        "{body}"
    );
}

// EXPR-3, CTRL-4, CTRL-14: if one arm omits the assignment, both the
// incoming choice and the replacement reach the later reference reader.
#[test]
fn conditional_write_keeps_both_reaching_bindings() {
    let body = route_body("maybe_rebind");
    assert_eq!(body.matches("::choose_pair_hgl(").count(), 2, "{body}");
    assert!(body.contains("flag_hgl.value(), ref_"), "{body}");
    assert!(body.contains("flag_hgl.value(), raw_hgl, ref_"), "{body}");
}

// EXPR-3/6/7/16/17, CTRL-14/15, TYPE-9: both the structural slot and
// designation of p must reach the switch, even across skipped writes.
#[test]
fn projection_tracks_loop_exits_and_skipped_operands() {
    for name in [
        "while_exit",
        "empty_comprehension",
        "carried_comprehension",
        "skipped_rhs",
        "skipped_or",
    ] {
        let body = route_body(name);
        let inputs = all_switch_inputs(body);
        assert!(
            inputs[0].contains("p_hgl.erased()") && inputs[0].contains(".as<::hgraph::REF<"),
            "{name}: {inputs:?}"
        );
    }
}

// CTRL-6/15, UNIT-12, TIME-10, END-10: failed paths and impossible
// zero-pass exits cannot add a projection to the earlier choice.
#[test]
fn reference_routes_survive_definite_writes_and_hoisting() {
    for name in [
        "single_pass",
        "several_passes",
        "switch_write",
        "hoisted_choice",
    ] {
        let body = route_body(name);
        assert!(
            body.contains("choose_pair_hgl(wiring_, flag_hgl.value(), ref_"),
            "{name}: {body}"
        );
    }
}

// EXPR-3/6/16/17, CTRL-5/6/14/15, TIME-10: the assignment reaching a
// projection excludes the original binding on every continuing path.
#[test]
fn only_reaching_writes_affect_the_choice() {
    let lost: Vec<_> = [
        "local_extent",
        "outer_extent",
        "last_copy",
        "condition_writes",
        "return_or_fail",
    ]
    .into_iter()
    .filter(|name| !route_body(name).contains("choose_pair_hgl(wiring_, flag_hgl.value(), ref_"))
    .collect();
    assert!(
        lost.is_empty(),
        "choices missing their designation: {lost:?}"
    );
}

// UNIT-12, END-10: a hoisted let needs storage for its reference too.
#[test]
fn hoisted_let_keeps_the_reference_of_its_initializer() {
    let body = route_body("hoisted_alias");
    let call = body
        .split_once("::presence_pair_hgl(wiring_, probe_hgl, ")
        .unwrap()
        .1;
    let alias = call.split_once(')').unwrap().0;
    assert!(
        alias.starts_with("ref_alias_") && body.contains(&format!("{alias} = ref_")),
        "{body}"
    );
}

// EXPR-9, CTRL-15/17, TIME-10, END-10: only the set and dictionary
// can stop after one pass. The list always overwrites the first copy.
#[test]
fn collection_passes_keep_designations_for_possible_collisions() {
    let mut dual = Vec::new();
    for name in ["set_passes", "dict_passes", "list_passes"] {
        let body = route_body(name);
        let inputs = all_switch_inputs(body);
        assert_eq!(inputs.len(), 1, "{body}");
        assert!(inputs[0].contains("p_hgl.erased()"), "{body}");
        assert!(
            inputs[0].contains("::hglrt::designated(wiring_, raw_hgl).as<::hgraph::REF<"),
            "{body}"
        );
        // raw is always a reference. Only p can need a second slot.
        if inputs[0].matches(".as<::hgraph::REF<").count() == 2 {
            dual.push(name);
        }
    }
    assert_eq!(dual, ["set_passes", "dict_passes"]);
}

/// The emitted text of the SDK fixture of #2105, shared by its tests.
fn capture_routes() -> &'static str {
    static CPP: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    CPP.get_or_init(|| {
        emit_checked(
            &[(
                "review.capture_routes.hgl",
                include_str!(
                    "../../hgl_cli/tests/hgraph/fixtures/captures/review.capture_routes.hgl"
                ),
            )],
            check_expanded_demands,
        )
    })
}

/// CTRL-15, EXPR-7, FN-16, FN-19: demand reaches the expanded declaration
/// wire and the actual slot supplying the returned pack item.
fn check_expanded_demands(lowered: &hgl_lower::Lowered) {
    use hgl_lower::references::{Demand, call_references, graph_routes};
    use hgl_lower::selection::Step;
    use hgl_lower::services::BodyId;
    use hgl_lower::wire::Wired;

    let program = lowered.program;
    let module = program.module_index("review.capture_routes").unwrap();
    let unit = &program.modules[module];
    let index = |name: &str| {
        unit.declarations
            .iter()
            .position(|d| d.name == name)
            .unwrap()
    };
    let call_in = |caller: &str, callee: &str| {
        let id = BodyId::Declared((module, index(caller)));
        let body = lowered.graphs.body(id).unwrap().as_ref().unwrap();
        let target = (module, index(callee));
        body.graph
            .body
            .iter()
            .flat_map(|s| &s.steps)
            .find_map(|step| {
                if let Step::Wire(wire) = step
                    && let Wired::Call { call, .. } = &wire.what
                    && call.callee.declaration() == Some(target)
                {
                    return Some((wire, call.as_ref()));
                }
                None
            })
            .unwrap_or_else(|| panic!("missing {callee} in {caller}"))
    };
    let graph = index("choose_saved");
    let hgl_analyser::Detail::Callable(signature) = &unit.details[graph] else {
        panic!("choose_saved")
    };
    let body = unit.bodies[graph].as_ref().unwrap();
    let routes = graph_routes(program, &lowered.instances, signature, body, false);
    let (saved, _) = call_in("choose_saved", "choose_presence");
    let (_, call) = call_in("chosen_saved", "choose_saved");
    let caller = call_references(program, &lowered.instances, call, Demand::Projected);
    assert_eq!(routes.forwarded, [2, 3].into());
    assert_eq!(caller.forwarded, routes.forwarded);
    assert_eq!(routes.uses.for_wire(saved), Demand::Projected);
    // GEN-13, UNIT-13, CTRL-5, FN-16: both specializations must find
    // their own expansion even when the erased pass contains a NaN.
    for caller in ["chosen_finite", "chosen_nan"] {
        let (_, call) = call_in(caller, "choose_tagged");
        let instance = lowered.instances.at(call.instance.unwrap()).unwrap();
        let routes = graph_routes(
            program,
            &lowered.instances,
            &instance.signature,
            &instance.body,
            false,
        );
        let arguments = call_references(program, &lowered.instances, call, Demand::Reference);
        assert_eq!(
            (routes.forwarded, arguments.forwarded),
            ([2, 3].into(), [2, 3].into()),
            "{caller}"
        );
    }
    // CTRL-15, EXPR-3: each pass overwrites x. Only the last item reaches unpack.
    for (caller, last) in [("chosen_pack", 2), ("chosen_pack_two", 3)] {
        let (_, pack) = call_in(caller, "via_pack");
        for demand in [Demand::Reference, Demand::Projected] {
            let routes = call_references(program, &lowered.instances, pack, demand);
            assert_eq!(routes.forwarded, [last].into(), "{caller}");
            assert_eq!(routes.arguments.get(last), demand, "{caller}");
            for earlier in 1..last {
                assert_eq!(
                    routes.arguments.get(earlier),
                    Demand::Ordinary,
                    "{caller} slot {earlier}"
                );
            }
        }
    }
}

/// The `compose` line of the capture child in the graph `name`.
fn captured_compose(name: &str) -> &'static str {
    let body = namespace_body(capture_routes(), &format!("namespace n_::{name}_hgl\n"));
    let start = body.find("// The `capture` of").expect("a capture child");
    let child = &body[start..];
    let end = child.find("\n    };").expect("the child's end");
    &child[..end]
}

const PAIR: &str = "::hgraph::NativeTSB<::hgl::review_hgl::capture_routes_hgl::m_::Pair_hgl>";

// ERR-7, TIME-10, FN-16 (#2105): an input the call gives to a `ref`
// parameter crosses as `REF<S>`; the child views it as `S` for the call.
#[test]
fn capture_keeps_the_designation_of_a_reference_input() {
    for name in [
        "gate_error",
        "named",
        "nested",
        "inside",
        "probed",
        "caught_data",
    ] {
        let child = captured_compose(name);
        assert!(
            child.contains("::hgraph::Port<::hgraph::REF<::hgraph::TS<::hgraph::Int>>> input_")
                && child.contains(".as<::hgraph::TS<::hgraph::Int>>()"),
            "{name}: {child}"
        );
    }
    // An ordinary input stays an ordinary port.
    let child = captured_compose("gate_error");
    assert!(
        child.contains("::hgraph::REF<::hgraph::TS<::hgraph::Int>>> input_00_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_02_"),
        "{child}"
    );
    let child = captured_compose("caught_data");
    assert!(
        child.contains("::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_"),
        "{child}"
    );
}

// EXPR-7, FN-16: an input also projected inside the call crosses on a
// value port and a separate `REF` port, and reaches a graph's `*_refs_` form.
#[test]
fn capture_keeps_both_routes_of_a_projected_reference() {
    for (name, callee) in [
        ("caught", "unpack"),
        ("wrapped", "wrap"),
        ("c_saved", "chosen_saved"),
        ("c_pack", "chosen_pack"),
        ("c_finite", "chosen_finite"),
        ("c_nan", "chosen_nan"),
    ] {
        let child = captured_compose(name);
        assert!(
            child.contains(&format!("::hgraph::Port<{PAIR}> input_"))
                && child.contains(&format!("::hgraph::Port<::hgraph::REF<{PAIR}>> ref_"))
                && child.contains(&format!("w_::{callee}_hgl_refs_(wiring_, input_"))
                && child.contains(&format!(".as<{PAIR}>())")),
            "{name}: {child}"
        );
    }
    // The parent gives the same port to both.
    let body = namespace_body(capture_routes(), "namespace n_::caught_hgl\n");
    assert!(
        body.contains("::hglrt::capture<captured_04_>(wiring_, probe_hgl, port_02_, port_02_)"),
        "{body}"
    );
    // Separately named arguments need only the reference route.
    let child = captured_compose("split");
    assert!(
        child.contains(&format!("::hgraph::Port<::hgraph::REF<{PAIR}>> input_"))
            && !child.contains("ref_"),
        "{child}"
    );
}

// FN-16, EXPR-7: a graph that projects a parameter and gives it whole to a
// `ref` reader has a second form taking the designation apart; its
// ordinary form and its callers without a designation are unchanged.
#[test]
fn a_graph_with_both_uses_has_a_refs_form() {
    let cpp = capture_routes();
    let whole = whole_namespace_body(cpp, "namespace n_::unpack_hgl\n");
    assert!(
        whole.contains("struct impl_refs_")
            && cpp.contains(&format!(
                "unpack_hgl_refs_(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> probe_hgl, ::hgraph::Port<{PAIR}> p_hgl, ::hgraph::Port<{PAIR}> ref_01_, ::std::source_location call_site_"
            ))
            && cpp.contains("unpack_hgl::impl_refs_::compose(wiring_, probe_hgl, p_hgl, ref_01_, call_site_)"),
        "{whole}"
    );
    // The second form gives `read` the designation and projects the value.
    let refs = &whole[whole.find("struct impl_refs_").unwrap()..];
    assert!(
        refs.contains("w_::read_hgl(wiring_, probe_hgl, ref_01_,"),
        "{refs}"
    );
    let ordinary = namespace_body(cpp, "namespace n_::unpack_hgl\n");
    assert!(
        ordinary.contains("w_::read_hgl(wiring_, probe_hgl, p_hgl,") && !ordinary.contains("ref_"),
        "{ordinary}"
    );
    // A graph with no such parameter has no second form.
    let checked = whole_namespace_body(cpp, "namespace n_::gate_error_hgl\n");
    assert!(!checked.contains(SPLIT_FORM), "{checked}");
    // CTRL-2: a branch passes its separate designation to the second form.
    let switched = whole_namespace_body(cpp, "namespace n_::switched_hgl\n");
    assert!(
        switched.contains("w_::unpack_hgl_refs_(wiring_, probe_hgl, x_hgl, ref_"),
        "{switched}"
    );
    // The direct call keeps the ordinary form.
    let direct = namespace_body(cpp, "namespace n_::direct_hgl\n");
    assert!(
        direct.contains("w_::unpack_hgl(wiring_, probe_hgl,") && !direct.contains("_refs_"),
        "{direct}"
    );
}

// EXPR-7, FN-16: a graph that reads a parameter both ways and returns it
// unchanged gives its designation on to the next call, wiring once.
#[test]
fn an_unchanged_return_keeps_the_designation_of_a_split_parameter() {
    let cpp = capture_routes();
    let whole = whole_namespace_body(cpp, "namespace n_::after_hgl\n");
    let refs = &whole[whole.find("struct impl_refs_").expect("a `*_refs_` form")..];
    assert!(
        refs.matches("w_::feed_hgl_refs_(wiring_, probe_hgl, p_hgl, ref_01_)")
            .count()
            == 1
            && refs.contains("w_::unpack_hgl_refs_(wiring_, probe_hgl, port_")
            && !refs.contains("w_::unpack_hgl(wiring_"),
        "{refs}"
    );
}

// CTRL-1, CTRL-13, FN-16: a graph returning a wiring-time choice of its
// parameters has a `*_refs_` form returning the chosen value and
// designation, which a caller with both routes takes apart.
#[test]
fn a_named_choice_returns_both_routes() {
    let cpp = capture_routes();
    let pair = format!("::std::pair<::hgraph::Port<{PAIR}>, ::hgraph::Port<{PAIR}>>");
    let choose = whole_namespace_body(cpp, "namespace n_::choose_hgl\n");
    let (ordinary, refs) = choose.split_at(choose.find("struct impl_refs_").unwrap());
    assert!(
        !ordinary.contains("::std::pair")
            && refs.contains(&format!("static {pair} compose("))
            && refs.contains("return {a_hgl, ref_01_};")
            && refs.contains("return {b_hgl, ref_02_};")
            && cpp.contains(&format!(
                "{pair} choose_hgl_refs_(::hgraph::Wiring& wiring_"
            )),
        "{choose}"
    );
    let chosen = whole_namespace_body(cpp, "namespace n_::chosen_hgl\n");
    let refs = &chosen[chosen.find("struct impl_refs_").unwrap()..];
    assert!(
        refs.contains("= ::hgl::review_hgl::capture_routes_hgl::m_::w_::choose_hgl_refs_(wiring_, yes_hgl, p_hgl, q_hgl, ref_01_, ref_02_);")
            && refs.contains(".second;")
            && refs.contains(".first;")
            && refs.contains("w_::unpack_hgl_refs_(wiring_, probe_hgl, port_"),
        "{refs}"
    );
    // The ordinary form keeps the one-port call.
    let ordinary = namespace_body(cpp, "namespace n_::chosen_hgl\n");
    assert!(
        ordinary.contains("w_::choose_hgl(wiring_, yes_hgl, p_hgl, q_hgl)")
            && !ordinary.contains("_refs_"),
        "{ordinary}"
    );
}

/// CTRL-5, FN-16: check the original body and the actual wire of its caller.
fn check_forwarded(lowered: &hgl_lower::Lowered, name: &str, expected: &[usize]) {
    use hgl_lower::references::{Demand, call_references, graph_routes};
    use hgl_lower::services::BodyId;
    use hgl_lower::wire::Wired;

    let program = lowered.program;
    let instances = &lowered.instances;
    let module = program.module_index("ranges").unwrap();
    let unit = &program.modules[module];
    let caller = format!("call_{name}");
    let index = unit
        .declarations
        .iter()
        .position(|d| d.name == caller)
        .unwrap();
    let id = BodyId::Declared((module, index));
    let graph = lowered.graphs.body(id).unwrap().as_ref().unwrap();
    let (_, wire) = graph.graph.call();
    let Wired::Call { call, .. } = &wire.what else {
        panic!("expected a call in {caller}")
    };
    let (owner, callee) = call.callee.declaration().unwrap();
    assert_eq!(owner, module);
    assert_eq!(unit.declarations[callee].name, name);
    let hgl_analyser::Detail::Callable(signature) = &unit.details[callee] else {
        panic!("{name}")
    };
    let body = unit.bodies[callee].as_ref().unwrap();
    let routes = graph_routes(program, instances, signature, body, false);
    let arguments = call_references(program, instances, call, Demand::Reference);
    let expected = expected.iter().copied().collect();
    assert_eq!(
        (&routes.forwarded, &arguments.forwarded),
        (&expected, &expected),
        "{name} and {caller}"
    );
}

// CTRL-5, CTRL-14, CTRL-15, EXPR-16, TYPE-10, FN-16: only surviving
// writes and returns can replace the continuation's endpoints (#3465).
#[test]
fn only_nonempty_ranges_select_the_return() {
    use std::fmt::Write;

    let mut source = String::from("module ranges\nstruct Pair { left: i64 }\n");
    let mut cases = Vec::new();
    let early = "if probe == 2 { return b }";
    for end in [0, 1] {
        writeln!(
            source,
            "fn held_{end}(xs: list<i64, {end}>) -> list<i64, {end}> => xs"
        )
        .unwrap();
        for (branch, arm) in [
            ("if", "if probe == 1 {"),
            ("switch", "switch probe { case 1:"),
        ] {
            for (kind, pass) in [
                ("range", format!("for i in 0..<{end} {{ {early} }}")),
                ("write", format!("for i in 0..<{end} {{ x = b\n {early} }}")),
                (
                    "nested",
                    format!(
                        "for i in 0..<{} {{ for j in 0..<i {{ {early} }} }}",
                        end + 1
                    ),
                ),
                ("list", format!("for i in held_{end}(xs) {{ {early} }}")),
            ] {
                let name = format!("{branch}_{kind}_{end}");
                let (init, result) = if kind == "write" {
                    ("var x = a", "x")
                } else {
                    ("", "a")
                };
                writeln!(source, r"
fn {name}(probe: i64, const yes: bool, a: Pair, b: Pair, xs: list<i64, {end}>) -> Pair {{
    {init}
    {arm} {pass} }}
    let _x = if probe == 1 {{ a.left }} else {{ b.left }}
    return if yes {{ {result} }} else {{ b }}
}}
fn call_{name}(probe: i64, p: Pair, q: Pair, xs: list<i64, {end}>) -> Pair => {name}(probe, true, p, q, xs)").unwrap();
                cases.push((name, end, kind));
            }
        }
    }
    // CTRL-5, EXPR-2: a temporal selection inside a returned argument
    // can also take the continuation (review.routes.hgl's tap_or_return).
    source.push_str(
        r#"fn first_pair(a: Pair, b: Pair) -> Pair => a
fn record_pair_presence(probe: i64, ref p: Pair) {
    inject global_state
    when modified(probe) { put(global_state, "seen_pair", valid(p)) }
}
"#,
    );
    for end in [0, 1] {
        writeln!(source, r"
fn tap_or_return_{end}(probe: i64, p: Pair, flag: bool, q: Pair) -> Pair {{
    record_pair_presence(probe, p)
    return first_pair(p, if flag {{
        for i in 0..<{end} {{ if probe == 2 {{ return q }} else {{ return p }} }}
        q
    }} else {{ q }})
}}
fn call_tap_or_return_{end}(probe: i64, p: Pair, flag: bool, q: Pair) -> Pair => tap_or_return_{end}(probe, p, flag, q)").unwrap();
    }
    // CTRL-15, EXPR-3, FN-16: the inner return triggers expansion but
    // disappears. Each swap must read the bindings left by the last pass.
    for (name, passes) in [("swap_once", 1), ("swap_twice", 2)] {
        writeln!(
            source,
            r"
fn {name}(probe: i64, a: Pair, b: Pair) -> Pair {{
    var x = a
    var y = b
    for i in 0..<{passes} {{
        for j in 0..<0 {{ if probe == 2 {{ return b }} }}
        let saved = x
        x = y
        y = saved
    }}
    return x
}}
fn call_{name}(probe: i64, a: Pair, b: Pair) -> Pair => {name}(probe, a, b)"
        )
        .unwrap();
    }
    let cpp = emit_checked(&[("ranges.hgl", &source)], |lowered| {
        for (name, end, _) in &cases {
            check_forwarded(lowered, name, if *end == 0 { &[2, 3] } else { &[] });
        }
        check_forwarded(lowered, "tap_or_return_0", &[1]);
        check_forwarded(lowered, "tap_or_return_1", &[]);
        check_forwarded(lowered, "swap_once", &[2]);
        check_forwarded(lowered, "swap_twice", &[1]);
    });
    for (name, end, kind) in cases {
        let body = whole_namespace_body(&cpp, &format!("namespace n_::{name}_hgl\n"));
        if kind == "list" {
            // CTRL-15: even zero positions evaluate the source once per form.
            let ordinary = namespace_body(&cpp, &format!("namespace n_::{name}_hgl\n"));
            assert_eq!(
                ordinary.matches(&format!("w_::held_{end}_hgl(")).count(),
                1,
                "{ordinary}"
            );
        }
        if end == 0 {
            let first = if kind == "write" {
                "return {x_hgl, ref_alias_"
            } else {
                "return {a_hgl, ref_02_};"
            };
            assert!(
                body.contains(first) && body.contains("return {b_hgl, ref_03_};"),
                "{body}"
            );
        } else {
            assert!(!body.contains("struct impl_refs_"), "{body}");
        }
    }
}

// FN-16, FN-20: a guarded graph returning a parameter unchanged forwards its
// designation through its `*_refs_` form, which checks the guard once.
#[test]
fn a_guarded_unchanged_return_forwards_its_designation() {
    let cpp = capture_routes();
    let guarded = whole_namespace_body(cpp, "namespace n_::guarded_hgl\n");
    let refs = &guarded[guarded.find("struct impl_refs_").unwrap()..];
    let refs = &refs[..refs.find("}  // namespace n_::guarded_hgl").unwrap()];
    assert!(
        refs.contains("return {p_hgl, ref_01_};") && refs.matches("\"gate.closed\"").count() == 1,
        "{refs}"
    );
    let after = whole_namespace_body(cpp, "namespace n_::after_guarded_hgl\n");
    let refs = &after[after.find("struct impl_refs_").unwrap()..];
    assert!(
        refs.contains("w_::guarded_hgl_refs_(wiring_, probe_hgl, p_hgl, true, ref_01_);")
            && refs.contains(".second;"),
        "{refs}"
    );
}

// CTRL-1, CTRL-5, CTRL-13, FN-16: every return of a `*_refs_` form gives
// both routes, including an early return, a return of another graph's
// choice, and a choice a reference-only reader takes.
#[test]
fn every_return_of_a_refs_form_forwards_both_routes() {
    let cpp = capture_routes();
    let early = whole_namespace_body(cpp, "namespace n_::choose_early_hgl\n");
    let refs = &early[early.find("struct impl_refs_").unwrap()..];
    assert!(
        refs.contains("return {a_hgl, ref_01_};") && refs.contains("return {b_hgl, ref_02_};"),
        "{refs}"
    );
    let again = whole_namespace_body(cpp, "namespace n_::choose_again_hgl\n");
    let refs = &again[again.find("struct impl_refs_").unwrap()..];
    assert!(
        refs.contains("w_::choose_hgl_refs_(wiring_, yes_hgl, a_hgl, b_hgl, ref_01_, ref_02_);")
            && refs.contains(".first, routes_"),
        "{refs}"
    );
    let presence = whole_namespace_body(cpp, "namespace n_::chosen_presence_hgl\n");
    let refs = &presence[presence.find("struct impl_refs_").unwrap()..];
    assert!(
        refs.contains("w_::choose_ticked_hgl_refs_(wiring_, yes_hgl, p_hgl, q_hgl, ref_01_")
            && refs.contains("w_::pair_presence_hgl(wiring_, probe_hgl, ref_temp_"),
        "{refs}"
    );
}

// CTRL-2, CTRL-5, CTRL-14, EXPR-7: a selection over a connection controls
// only its own returns and writes, and a returned local keeps both routes
// even where a reference reader also uses it.
#[test]
fn only_a_selection_over_a_connection_makes_a_new_endpoint() {
    let cpp = capture_routes();
    let refs_of = |name: &str| {
        let body = whole_namespace_body(cpp, &format!("namespace n_::{name}_hgl\n"));
        body[body.find("struct impl_refs_").unwrap()..].to_owned()
    };
    // CTRL-5, FN-16: the empty loop in choose_after leaves both ports live.
    let after = refs_of("chosen_after");
    assert!(
        after.contains("w_::choose_after_hgl_refs_(wiring_, probe_hgl, yes_hgl, p_hgl, q_hgl, ref_01_, ref_02_);")
            && after.contains(".first;")
            && after.contains(".second;"),
        "{after}"
    );
    let inner = refs_of("choose_inner");
    assert!(
        inner.contains("return {a_hgl, ref_") && inner.contains("return {b_hgl, ref_"),
        "{inner}"
    );
    let written = refs_of("choose_written");
    assert!(written.contains("return {x_hgl, ref_alias_"), "{written}");
    let seen = refs_of("choose_seen");
    assert!(
        seen.contains("w_::choose_hgl_refs_(wiring_, yes_hgl, a_hgl, b_hgl, ref_")
            && seen.contains("return {x_hgl, ref_alias_"),
        "{seen}"
    );
}

// CTRL-1, CTRL-5, EXPR-7: a bypassed wiring-time arm leaves the other
// path's return forwarding, and a paired form takes both routes of a call
// it returns, even where the callee reads its inputs only by reference.
#[test]
fn a_paired_form_forwards_past_a_bypassed_arm_and_through_a_returned_call() {
    let cpp = capture_routes();
    let refs_of = |name: &str| {
        let body = whole_namespace_body(cpp, &format!("namespace n_::{name}_hgl\n"));
        body[body.find("struct impl_refs_").unwrap()..].to_owned()
    };
    let bypassed = refs_of("choose_bypassed");
    assert!(bypassed.contains("return {a_hgl, ref_"), "{bypassed}");
    let relayed = refs_of("choose_relayed");
    assert!(
        relayed.contains(
            "w_::choose_presence_hgl_refs_(wiring_, probe_hgl, yes_hgl, a_hgl, b_hgl, ref_"
        ) && relayed.contains(".first, routes_"),
        "{relayed}"
    );
    // CTRL-15, EXPR-7, FN-16: an expanded local also keeps the value port.
    let saved = refs_of("choose_saved");
    assert!(
        saved.contains("w_::choose_presence_hgl_refs_(wiring_, probe_hgl, yes_hgl, a_hgl, b_hgl, ref_02_, ref_03_);"),
        "{saved}"
    );
}

/// The emitted text of the fixture `name`, which its tests share in `cache`.
fn emitted_once(
    cache: &'static std::sync::OnceLock<String>,
    name: &str,
    source: &str,
) -> &'static str {
    cache.get_or_init(|| emit_modules(&[(name, source)]))
}

/// The emitted text of the SDK fixture of #2120, shared by its tests.
fn anonymous_routes() -> &'static str {
    static CPP: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    let source =
        include_str!("../../hgl_cli/tests/hgraph/fixtures/branches/review.anonymous_routes.hgl");
    emitted_once(&CPP, "review.anonymous_routes.hgl", source)
}

const ROUTED: &str = "::hgraph::NativeTSB<::hgl::review_hgl::anonymous_routes_hgl::m_::Pair_hgl>";

// EXPR-7, FN-14, FN-16 (#2120): an anonymous function is written once for
// its one call, in the form that call needs, so nested ones stay linear.
#[test]
fn an_anonymous_function_takes_a_separate_designation() {
    let cpp = anonymous_routes();
    let mut helpers = 0;
    let mut split = 0;
    for (at, _) in cpp.match_indices("struct anonymous_") {
        let helper = &cpp[at..];
        let compose = &helper[..helper.find("\n    {").expect("a compose head")];
        let name = &helper["struct ".len()..helper.find('\n').unwrap()];
        assert_eq!(
            cpp.matches(&format!("struct {name}\n")).count(),
            1,
            "{name}"
        );
        assert_eq!(
            cpp.matches(&format!("{name}::compose(")).count(),
            1,
            "{name}"
        );
        helpers += 1;
        split += usize::from(compose.contains(&format!("::hgraph::Port<{ROUTED}> ref_")));
    }
    assert!(split > 0 && split < helpers, "{split} of {helpers}");
}

// MAP-2, EXPR-7 (#2617): the child of a map reads the parts of a whole struct
// or fixed list through `whole_input`. An input with no parts, or one only a
// `ref` reader takes, is as it was.
#[test]
fn a_callback_reads_parts_of_a_whole_input() {
    let cpp = anonymous_routes();
    let of = |name: &str| namespace_body(cpp, &format!("namespace n_::{name}_hgl\n"));
    for name in [
        "mapped_literal",
        "mapped_rebuilt_whole",
        "mapped_literal_reference",
    ] {
        let body = of(name);
        assert!(
            body.contains("::hglrt::whole_input<")
                && body.contains("inputs_[1].is_structural_source()"),
            "{name}:\n{body}"
        );
    }
    for name in ["mapped_reference", "two", "unsourced"] {
        assert!(!of(name).contains("whole_input"), "{name}");
    }
}

// TIME-10, EXPR-9, EXPR-15 (#2618): a connection that may be made of separate
// ones goes through `designated` wherever a `REF` input takes it: a node's
// `ref` parameter, a follower of a `ref` result, and an input of a map or a
// branch. An ordinary reader and a scalar are as they were.
#[test]
fn a_made_connection_is_designated_for_a_ref_reader() {
    let cpp = emit_modules(&[(
        "review.made_references.hgl",
        include_str!("../../hgl_cli/tests/hgraph/fixtures/branches/review.made_references.hgl"),
    )]);
    let of = |name: &str| namespace_body(&cpp, &format!("namespace n_::{name}_hgl\n"));
    for name in ["mapped_capture", "mapped_whole", "mapped_both", "in_branch"] {
        let body = of(name);
        assert!(
            body.contains("::hglrt::designated(wiring_, ") && body.contains(").as<::hgraph::REF<"),
            "{name}:\n{body}"
        );
    }
    let wired = |name: &str| {
        let from = format!("n_::{name}_hgl::impl_>(");
        let (_, call) = cpp.split_once(&from).expect("the node is wired");
        call.split_once('\n').expect("a line").0.to_string()
    };
    for (name, port) in [
        ("present", "whole_hgl"),
        ("present_pair", "whole_hgl"),
        ("present_nest", "whole_hgl"),
        ("present_tuple", "whole_hgl"),
        ("present_rows", "whole_hgl"),
        ("follow", "whole_hgl"),
        ("follow_pair", "::hglrt::field_port<0>(nest_hgl)"),
    ] {
        let call = wired(name);
        assert!(
            call.contains(&format!("::hglrt::designated(wiring_, {port})")),
            "{name}: {call}"
        );
    }
    for name in ["total", "first", "nested_left"] {
        let call = wired(name);
        assert!(!call.contains("designated"), "{name}: {call}");
    }
}

// EXPR-2, FN-16, TIME-10 (#1657): an argument keeps the designation of what is
// bound where it is written, not of what a later argument binds.
#[test]
fn an_argument_is_routed_before_a_later_one_rebinds_it() {
    let cpp = emit_modules(&[(
        "demo.argument_order.hgl",
        include_str!("fixtures/demo.argument_order.hgl"),
    )]);
    for name in ["on_each_arm", "on_one_arm"] {
        let inputs = switch_inputs_of(&cpp, name);
        assert!(inputs.contains(", q_hgl.erased(), "), "{name}: {inputs}");
        assert!(
            inputs.contains("::hglrt::designated(wiring_, z_hgl).as<::hgraph::REF<"),
            "{name}: {inputs}"
        );
    }
    // By value, `q, v, z`; and as a reference what the reader takes whole: `z`
    // of an argument, and `q` where the part's value binds the root before it
    // is read (GEN-21e.2).
    for (name, reference) in [("projected", "z"), ("replaced", "q")] {
        let body = namespace_body(&cpp, &format!("namespace n_::{name}_hgl\n"));
        let taken = format!("(wiring_, b_hgl, q_hgl, v_hgl, z_hgl, {reference}_hgl, n_hgl)");
        assert!(body.contains(&taken), "{name}: {body}");
    }
}

// MAP-2, RED-5, FN-14, TIME-10 (#2120): a connection the callback gives to a
// `ref` reader enters the child as `REF<S>`, beside a value port where the
// callback also projects it. An ordinary capture is unchanged.
#[test]
fn a_callback_keeps_the_designation_of_a_whole_input() {
    let cpp = anonymous_routes();
    let of = |name: &str| namespace_body(cpp, &format!("namespace n_::{name}_hgl\n"));
    let (value, reference) = (
        format!("::hgraph::Port<{ROUTED}>"),
        format!("::hgraph::Port<::hgraph::REF<{ROUTED}>>"),
    );
    for name in ["mapped", "mapped_whole", "mapped_declared"] {
        let body = of(name);
        assert!(
            body.contains(&format!("{value} input_1_, {reference} ref_1_)"))
                || body.contains(&format!("{value} input_1_, {reference} ref_1_,")),
            "{name}: {body}"
        );
    }
    let body = of("mapped_reference");
    assert!(
        body.contains(&format!("{reference} input_1_)")) && !body.contains("ref_1_"),
        "{body}"
    );
    let body = of("folded");
    assert!(
        body.contains(&format!("::hglrt::captures<{value}, {reference}>")),
        "{body}"
    );
    let body = of("folded_reference");
    assert!(
        body.contains(&format!("::hglrt::captures<{reference}>")),
        "{body}"
    );
    let body = of("sum_first");
    assert!(
        body.contains("::hglrt::captures<::hgraph::Port<::hgraph::TS<::hgraph::Int>>>"),
        "{body}"
    );
    // CTRL-2: a branch around the map keeps both routes of a whole argument.
    // The map in the branch has an array of inputs of its own.
    let body = of("mapped_whole_in_branch");
    let (_, inputs) = body.split_once("> inputs_{").expect("a switch");
    let (inputs, _) = inputs.split_once("};").expect("the inputs' end");
    assert!(
        inputs.contains("x_hgl.erased()")
            && inputs.contains(&format!(".as<::hgraph::REF<{ROUTED}>>().erased()")),
        "{inputs}"
    );
}

/// The module of `review.capture_results`: what a capture's `.value` passes on
/// (#2111), and a branch that reads a capture made outside it (#2134).
fn capture_results() -> &'static str {
    static CPP: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    let source =
        include_str!("../../hgl_cli/tests/hgraph/fixtures/captures/review.capture_results.hgl");
    emitted_once(&CPP, "review.capture_results.hgl", source)
}

/// ERR-7, FN-16, TIME-10 (#2111): the child of a capture gives a designation
/// beside its value where its call may return one, and none where a node of
/// the call makes the result.
#[test]
fn a_capture_returns_the_designation_of_its_call() {
    let of = |name: &str| namespace_body(capture_results(), &format!("namespace n_::{name}_hgl\n"));
    let marked = "static constexpr bool returns_designation = true;";
    let given = "return ::hglrt::designating<::hgraph::TS<::hgraph::Int>>(wiring_, ";
    for name in [
        "prices",
        "forwarded_prices",
        "generic_prices",
        "argument_prices",
        "inner",
        "nested_prices",
        "inner_kept",
        "nested_kept",
        "inner_same",
        "nested_argument",
        "failed_prices",
        "left_prices",
        "stopped_prices",
        "switched_prices",
    ] {
        let body = of(name);
        assert_eq!(body.matches(marked).count(), 1, "{name}: {body}");
        assert_eq!(body.matches(given).count(), 1, "{name}: {body}");
    }
    // EXPR-7: a part is designated through the reference to the whole.
    let body = of("left_prices");
    let whole =
        "::hgraph::REF<::hgraph::NativeTSB<::hgl::review_hgl::capture_results_hgl::m_::Pair_hgl>>";
    assert!(
        body.contains(&format!("::hgraph::Port<{whole}> ref_"))
            && body.contains("::hglrt::captured_argument(wiring_, input_")
            && body.contains("::hglrt::has_own_ticks("),
        "{body}"
    );
    // ERR-8: an argument is given on as a reference only where it is one. What
    // crosses beside an ordinary argument does not restart the part.
    for name in ["argument_prices", "stopped_saved", "share_error"] {
        let body = of(name);
        for told in ["passes_designation", "capture_ignores"] {
            let told = format!("bool {told}(std::size_t index) {{ return index == ");
            assert_eq!(body.matches(&told).count(), 1, "{name}: {body}");
        }
    }
    for name in ["prices", "forwarded_prices", "switched_prices"] {
        let body = of(name);
        assert!(!body.contains("passes_designation"), "{name}: {body}");
    }
    for name in ["copied_prices", "priced", "fault"] {
        let body = of(name);
        assert!(body.contains("::hglrt::capture<captured_"), "{body}");
        assert!(!body.contains(marked), "{name}: {body}");
        assert!(!body.contains(given), "{name}: {body}");
    }
}

/// ERR-7, CTRL-2 (#2134): a branch takes the connections it reads of a capture
/// outside it, each once, and the capture is wired once around it.
#[test]
fn a_branch_takes_the_connections_of_a_capture() {
    let of = |name: &str| namespace_body(capture_results(), &format!("namespace n_::{name}_hgl\n"));
    for (name, values, errors) in [("priced", 1, 0), ("fault", 0, 1), ("both_fields", 1, 1)] {
        let body = of(name);
        let count = |text: &str| body.matches(text).count();
        assert_eq!(count("::hglrt::captured_value(a_hgl)"), values, "{body}");
        assert_eq!(count("::hglrt::captured_error(a_hgl)"), errors, "{body}");
        assert_eq!(count("::hglrt::capture<captured_"), 1, "{body}");
    }
    // A branch in a branch takes what the outer one was given.
    let body = of("in_two_branches");
    let taken = body.matches("::hglrt::captured_value(a_hgl)").count();
    assert_eq!((taken, all_switch_inputs(body).len()), (1, 2), "{body}");
    // CTRL-13, FN-16: with an ordinary reader too, the branch takes both. A
    // graph that has both readers is given one port for them.
    for name in ["mixed_inside", "mixed_fields", "mixed_graph"] {
        let body = of(name);
        let inputs = all_switch_inputs(body);
        let slots = inputs[0].matches(".erased()").count();
        let references = inputs[0].matches(".as<::hgraph::REF<").count();
        assert_eq!((slots, references), (2, 1), "{name}: {body}");
        let crossed = body.contains("const ::hglrt::CrossedPort crossed_");
        assert_eq!(crossed, name == "mixed_graph", "{name}: {body}");
    }
    // FN-16: a `ref` reader in the branch gets the designation.
    let body = of("saved_inside");
    let inputs = all_switch_inputs(body);
    assert!(
        inputs[0].contains(".as<::hgraph::REF<::hgraph::TS<::hgraph::Int>>>().erased()"),
        "{body}"
    );
}

/// The emitted graphs using the plain abstract struct Shape.
fn given_graphs() -> &'static str {
    static CPP: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    let source =
        include_str!("../../hgl_cli/tests/hgraph/fixtures/struct_connections/given.graphs.hgl");
    emitted_once(&CPP, "given.graphs.hgl", source)
}

/// FN-16: returning a plain abstract struct samples its fields too.
#[test]
fn a_reference_to_an_abstract_struct_samples_its_parts() {
    let body = namespace_body(given_graphs(), "namespace n_::pick_hgl\n");
    assert_eq!(body.matches("::hglrt::sample_parts(").count(), 2, "{body}");
}

/// TIME-9a.1, ERR-7: branches that keep the struct a connection was given take
/// a capture's connection too, in the order of their parameters.
#[test]
fn a_branch_takes_an_abstract_struct_beside_a_capture() {
    let unit = given_graphs();
    let body = namespace_body(unit, "namespace n_::beside_a_capture_hgl\n");
    let (_, taken) = body
        .split_once("::hglrt::GivenBranches<")
        .expect("branches");
    let (taken, _) = taken.split_once("};").expect("the inputs' end");
    assert!(taken.contains("{wiring_, shape_hgl, field_"), "{body}");
    assert_eq!(
        body.matches("::hglrt::captured_value(seen_hgl)").count(),
        1,
        "{body}"
    );
}
