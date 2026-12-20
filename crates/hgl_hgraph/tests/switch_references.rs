//! Verify that `hgl_lower::references` and the hgraph `switch_` emitter
//! preserve `REF<S>` on captured inputs that may flow to a `ref` parameter or
//! whole-parameter designation follower across branch boundaries, while
//! leaving plain inputs and ordinary readers unchanged (CTRL-2, TIME-10,
//! FN-16; core's END-10; #2051).

use hgl_analyser::{ParsedFile, analyse};
use hgl_diagnostics::{Diagnostics, render};
use hgl_hgraph::{CALLABLE_LIMITS, transpile_for};
use hgl_lexer::{lex, literal};
use hgl_parser::{Entry, Limits, parse};
use hgl_source::SourceMap;

/// Lexes, parses, analyses, lowers, and emits `files` (plus core), returning
/// every generated module source concatenated for inspection.
fn emit_modules(files: &[(&str, &str)]) -> String {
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
    let lowered = hgl_lower::lower(&program, CALLABLE_LIMITS, &mut diagnostics);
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

/// Extracts the `inputs_{...};` initializer inside function `fn_name`.
fn switch_inputs_of<'a>(cpp: &'a str, fn_name: &str) -> &'a str {
    let marker = format!("namespace n_::{fn_name}_hgl\n");
    let start = cpp
        .find(&marker)
        .unwrap_or_else(|| panic!("missing function {fn_name} in:\n{cpp}"));
    let inputs_start = cpp[start..]
        .find("inputs_{")
        .unwrap_or_else(|| panic!("missing switch inputs in {fn_name}:\n{}", &cpp[start..]));
    let inputs_end = cpp[start + inputs_start..]
        .find("};")
        .unwrap_or_else(|| panic!("unterminated inputs_ in {fn_name}"));
    &cpp[start + inputs_start..start + inputs_start + inputs_end + 2]
}

/// CTRL-2, TIME-10, FN-16 (#2051): direct branch, nested forwarding graphs
/// (including cross-module and generic), sink branch, mixed ref/ordinary
/// branches, local alias, return-forwarding graph, higher-order callback,
/// whole-parameter designation follower, and `switch` preserve `REF<S>` on
/// the reference-flowing captured input while leaving ordinary captures plain.
#[test]
fn switch_preserves_reference_inputs_without_casting_ordinary_inputs() {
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
    let cpp = emit_modules(&[("review.helper.hgl", helper), ("review.across.hgl", main)]);

    let direct = switch_inputs_of(&cpp, "direct_branch");
    assert_eq!(
        direct,
        "inputs_{probe_hgl.erased(), x_hgl.as<::hgraph::REF<::hgraph::TS<::hgraph::Int>>>().erased()};"
    );

    let ordinary = switch_inputs_of(&cpp, "ordinary_only");
    assert_eq!(ordinary, "inputs_{a_hgl.erased(), probe_hgl.erased()};");

    let outer = switch_inputs_of(&cpp, "through");
    assert_eq!(
        outer,
        "inputs_{show_hgl.erased(), x_hgl.as<::hgraph::REF<::hgraph::TS<::hgraph::Int>>>().erased(), probe_hgl.erased()};"
    );

    let inner = switch_inputs_of(&cpp, "inner");
    assert_eq!(
        inner,
        "inputs_{x_hgl.as<::hgraph::REF<::hgraph::TS<::hgraph::Int>>>().erased(), probe_hgl.erased()};"
    );

    let cross_outer = switch_inputs_of(&cpp, "cross_through");
    assert!(
        cross_outer.contains("x_hgl.as<::hgraph::REF<::hgraph::TS<::hgraph::Int>>>().erased()")
            && cross_outer.contains("show_hgl.erased()")
            && cross_outer.contains("probe_hgl.erased()"),
        "{cross_outer}"
    );
    let cross_inner = switch_inputs_of(&cpp, "cross_inner");
    assert!(
        cross_inner.contains("x_hgl.as<::hgraph::REF<::hgraph::TS<::hgraph::Int>>>().erased()")
            && cross_inner.contains("probe_hgl.erased()"),
        "{cross_inner}"
    );

    // Check both the inner and outer switches inside `mixed`.
    let mixed_start = cpp.find("namespace n_::mixed_hgl\n").unwrap();
    let mixed_end = cpp[mixed_start..].find("}  // namespace w_").unwrap();
    let mixed_body = &cpp[mixed_start..mixed_start + mixed_end];
    let mixed_inputs: Vec<&str> = mixed_body
        .match_indices("inputs_{")
        .map(|(at, _)| {
            let end = mixed_body[at..].find("};").unwrap();
            &mixed_body[at..at + end + 2]
        })
        .collect();
    assert_eq!(mixed_inputs.len(), 2, "{mixed_body}");
    for inputs in &mixed_inputs {
        assert!(
            inputs.contains("x_hgl.as<::hgraph::REF<::hgraph::TS<::hgraph::Int>>>().erased()")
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
        "via_relay_ord",
        "by_switch",
        "via_hof",
    ] {
        let inputs = switch_inputs_of(&cpp, name);
        assert!(
            inputs.contains("x_hgl.as<::hgraph::REF<::hgraph::TS<::hgraph::Int>>>().erased()")
                && inputs.contains("probe_hgl.erased()"),
            "{name}: {inputs}"
        );
    }

    for marker in ["gen_through_hgl", "gen_inner_hgl"] {
        let start = cpp
            .find(marker)
            .unwrap_or_else(|| panic!("missing generic instance {marker}"));
        let inputs_start = cpp[start..]
            .find("inputs_{")
            .unwrap_or_else(|| panic!("missing inputs_ in {marker}"));
        let inputs_end = cpp[start + inputs_start..].find("};").unwrap();
        let inputs = &cpp[start + inputs_start..start + inputs_start + inputs_end + 2];
        assert!(
            inputs.contains("x_hgl.as<::hgraph::REF<::hgraph::TS<::hgraph::Int>>>().erased()")
                && inputs.contains("probe_hgl.erased()"),
            "{marker}: {inputs}"
        );
    }
}
