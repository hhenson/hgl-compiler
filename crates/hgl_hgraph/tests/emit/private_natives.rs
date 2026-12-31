//! Check the private Core calls at the analyser and C++ emitter boundaries.
//! Their declarations can land in Core once the target provides them.

use hgl_analyser::{CORE_FILES, Program};
use hgl_diagnostics::{Diagnostics, render};
use hgl_hgraph::{CALLABLE_LIMITS, runtime, transpile_for};
use hgl_source::SourceMap;

/// Supply each pending declaration only until the pin carries it. Exercise
/// the actual debug_print, dictionary fallback and recorder bodies.
fn read(core_part: &str, user: &str) -> (SourceMap, Program, Diagnostics) {
    let mut core = CORE_FILES.map(|(name, text)| {
        let text = text
            .replace("write(format(fmt_str,", "write(_format_value(fmt_str,")
            .replace("get<T>(store, key)", "_dict_get(store, key)")
            .replace(
                "stop { put(global_state, key, entries)",
                "stop { _store_put(global_state, key, entries)",
            );
        (name, text)
    });
    for (part, declaration) in [
        (
            "formatting",
            r#"native const fn _format_value<...As, ...Ks>{
    const not_valid: str = "<not valid>",
    const ticked: str = "*",
}(const fmt_str: str, args: ...As, kwargs: ...{Ks}) -> str"#,
        ),
        (
            "capabilities",
            "native const fn _store_put<V>(store: GlobalState, const key: str, value: V)",
        ),
        (
            "capabilities",
            "native const fn _dict_get<K, T>(store: dict<K, T>, key: K) -> result<T, error>",
        ),
        (
            "key_sets",
            "native const fn _dict_keys<K, V>(dictionary: dict<K, V>) -> set<K>",
        ),
        (
            "tenors",
            "native const fn rolling_number(value: Rolling) -> i64",
        ),
        (
            "key_sets",
            "export operator difference<T>(a: set<T>, b: set<T>) -> set<T>
native impl const fn difference<T>(a: set<T>, b: set<T>) -> set<T>
native impl fn difference<T>(a: set<T>, b: set<T>) -> set<T>",
        ),
    ] {
        let prefix = declaration.split(['<', '(']).next().unwrap();
        if core.iter().any(|(_, text)| text.contains(prefix)) {
            continue;
        }
        let file = format!("<core>/native/{part}.hgl");
        let (_, text) = core.iter_mut().find(|(name, _)| *name == file).unwrap();
        text.push('\n');
        text.push_str(declaration);
        text.push('\n');
    }
    let files = core.iter().map(|(name, text)| (*name, text.as_str()));
    super::read_program(files.chain([("private.hgl", core_part), ("m.hgl", user)]))
}

/// DBG-3, FMT-9, GEN-7: a bad mark and the graph clock reject through
/// forwarded packs. IDX-4 still checks the public fallback's type.
/// CAP-6, TIME-8: a private write binds the key's type
/// and cannot take the recorder's key in an ordinary helper.
#[test]
fn private_calls_keep_value_format_and_store_checks() {
    let (sources, _, diagnostics) = read(
        r#"module core part private_checks
const fn save(store: GlobalState) {
    _store_put(store, "count", 7)
    let wrong: str = get(store, "count")
    _store_put(store, "run.output", 7)
}
"#,
        r#"module m
const fn bad_mark() { debug_print("{*}", 7) }
const fn bad_clock() { debug_print("{engine_time}") }
const fn bad_default(book: dict<str, i64>) { let wrong = get(book, "a", "bad") }
"#,
    );
    let mut findings: Vec<_> = diagnostics
        .as_slice()
        .iter()
        .map(|d| {
            let file = sources.file(d.primary.file);
            (
                file.name(),
                file.line_col(d.primary.span.start).line,
                d.code.as_str(),
            )
        })
        .collect();
    findings.sort_unstable();
    assert_eq!(
        findings,
        [
            ("m.hgl", 2, "format.specifier"),
            ("m.hgl", 3, "format.argument"),
            ("m.hgl", 4, "lookup.default_type"),
            ("private.hgl", 4, "store.key_type"),
            ("private.hgl", 5, "store.reserved_key"),
        ],
        "{}",
        render::to_string(&sources, &diagnostics)
    );
}

/// NATIVE-7, IDX-4, SET-1, TEN-8, FMT-4: call each provider directly.
/// CAP-6, CRUN-8: only the recorder bypasses the runtime key check.
#[test]
fn private_calls_bind_the_value_providers() {
    let (sources, program, mut diagnostics) = read(
        r#"module core part private_checks
export const fn keys_held<K, V>(book: dict<K, V>) -> set<K> => _dict_keys(book)
export const fn rolling_code(rule: Rolling) -> i64 => rolling_number(rule)
export fn saved(input: i64) -> i64 {
    inject global_state
    when {
        _store_put(global_state, "count", input)
        return input
    }
}
"#,
        r#"module m
impl const fn convert(value: Rolling) -> i64 => 99
test providers {
    let book: dict<str, i64?> = {"held": null}
    let fallback: i64? = 7
    assert get(book, "held", fallback) == null
    let expected: set<str> = {"held",}
    assert keys_held(book) == expected
    assert rolling_code(Rolling.preceding) == 2
    debug_print("{:x} {label}", 15, label: "hex")
    assert eval saved(input: [1]) == [1]
}
"#,
    );
    assert!(
        !diagnostics.has_errors(),
        "{}",
        render::to_string(&sources, &diagnostics)
    );
    let lowered = hgl_lower::lower(
        &program,
        CALLABLE_LIMITS,
        hgl_hgraph::RETURNING_PASSES,
        &mut diagnostics,
    );
    let output = transpile_for(&lowered, &runtime::provides, None, &mut diagnostics);
    assert!(
        diagnostics.is_empty(),
        "{}",
        render::to_string(&sources, &diagnostics)
    );
    let test = output
        .tests
        .iter()
        .find(|test| test.name == "providers")
        .unwrap();
    assert!(test.blocked.is_none(), "{:?}", test.blocked);
    // UNIT-1, GEN-2: the provider calls are spread across
    // different Core parts. Check every Core unit linked by this test.
    let executable = &output.executables[test.executable.expect("runnable providers test")];
    let core: Vec<_> = executable
        .units
        .iter()
        .map(|&index| &output.units[index])
        .filter(|unit| unit.module == "core")
        .map(|unit| {
            output
                .files
                .iter()
                .find(|file| file.path == unit.source)
                .expect("source of linked Core unit")
                .text
                .as_str()
        })
        .collect();
    for call in [
        "::hglrt::get_dict_result<::hgraph::Str, ::std::optional<::hgraph::Int>>",
        "::hglrt::keys_dict_K__V_<::hgraph::Str, ::std::optional<::hgraph::Int>>",
        "::hglrt::convert_E<::hgraph::Int>(rule_hgl)",
        "::fmt::format_to(",
    ] {
        assert!(
            core.iter().any(|unit| unit.contains(call)),
            "missing {call}"
        );
    }
    let writes: Vec<_> = core
        .iter()
        .flat_map(|unit| unit.lines())
        .filter(|line| line.contains("put_GlobalState_str_V"))
        .collect();
    assert_eq!(writes.len(), 2, "{writes:?}");
    for (ty, checked) in [("::hglrt::list<", false), ("::hgraph::Int>", true)] {
        let write = writes
            .iter()
            .find(|line| line.contains(&format!("put_GlobalState_str_V<{ty}")))
            .unwrap_or_else(|| panic!("missing write for {ty} in {writes:?}"));
        assert_eq!(write.contains("checked_store_key"), checked, "{write}");
    }
}

/// SET-3, GEN-5, FN-3: two ordinary sets select the value candidate, in a
/// graph too. A connection selects the temporal one, and an ordinary set
/// beside it is a constant of the type the call gives `set<T>`, also where the
/// call is captured (ERR-7).
#[test]
fn a_difference_binds_its_value_and_its_temporal_provider() {
    let (sources, program, mut diagnostics) = read(
        "module core part private_checks\n",
        r#"module m
const fn apart(a: set<str>, b: set<str>) -> set<str> => difference(a, b)
export fn both(a: set<str>, b: set<str>) -> set<str> => difference(a, b)
export fn weekdays(a: set<str>) -> set<str> => difference(a, {"sat", "sun"})
export fn missing(b: set<str>) -> set<str> => difference({"mon", "sat"}, b)
export fn caught(a: set<str>) -> set<str> {
    let held = capture(difference, a, {"sat",})
    return held.value
}
fn kept(const days: set<str>, tick: i64) -> set<str> {
    when modified(tick) { return days }
}
export fn ordinary(tick: i64) -> set<str> {
    let left: set<str> = {"mon", "sat"}
    let right: set<str> = {"sat",}
    return kept(difference(left, right), tick)
}
test values { assert apart({"mon", "sat"}, {"sat",}) == {"mon",} }
"#,
    );
    assert!(
        !diagnostics.has_errors(),
        "{}",
        render::to_string(&sources, &diagnostics)
    );
    let lowered = hgl_lower::lower(
        &program,
        CALLABLE_LIMITS,
        hgl_hgraph::RETURNING_PASSES,
        &mut diagnostics,
    );
    let output = transpile_for(&lowered, &runtime::provides, None, &mut diagnostics);
    assert!(
        diagnostics.is_empty(),
        "{}",
        render::to_string(&sources, &diagnostics)
    );
    let text: String = output
        .files
        .iter()
        .filter(|file| file.path.contains("mod-m"))
        .map(|file| file.text.as_str())
        .collect();
    let count = |call: &str| text.matches(call).count();
    assert_eq!(
        count("::hglrt::wire_difference_set_T__set_T_("),
        4,
        "{text}"
    );
    assert_eq!(count("::hglrt::difference_set_T__set_T_"), 2, "{text}");
    let constant = "::hglrt::constant<::hglrt::set<::hgraph::Str>, ::hgraph::TSS<::hgraph::Str>>";
    assert_eq!(count(constant), 3, "{text}");
}
