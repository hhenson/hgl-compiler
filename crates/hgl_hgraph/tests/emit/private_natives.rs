//! Check the private Core calls at the analyser and C++ emitter boundaries.
//! Their declarations can land in Core once the target provides them.

use hgl_analyser::{CORE_FILES, Program};
use hgl_diagnostics::{Category, Diagnostics, render};
use hgl_hgraph::{Output, runtime, transpile_for};
use hgl_source::SourceMap;

/// Supply each pending declaration only until the pin carries it. Exercise
/// the actual debug_print, dictionary fallback and recorder bodies.
fn read(core_part: &str, user: &str) -> (SourceMap, Program, Diagnostics) {
    let mut core = CORE_FILES.map(|(name, text)| {
        let text = text
            .replace("write(format(fmt_str,", "write(_format_value(fmt_str,")
            .replace("get<T>(store, key)", "_dict_get(store, key)")
            // OPS-14: exercise the comparison with the upcoming Core size path.
            .replace(
                "list_length(lhs), list_length(rhs)",
                "_list_len(lhs), _list_len(rhs)",
            )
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
            "collection_operations",
            "native const fn _set_has<T>(store: set<T>, key: T) -> bool",
        ),
        (
            "collection_operations",
            "native const fn _set_insert<T>(var values: set<T>, member: T)",
        ),
        (
            "collection_operations",
            "native const fn _list_len<T>(values: list<T>) -> i64",
        ),
        (
            "collection_operations",
            "native const fn _set_len<T>(values: set<T>) -> i64",
        ),
        (
            "collection_operations",
            "native const fn _dict_len<K, V>(values: dict<K, V>) -> i64",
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

/// What the target writes for the program of [`read`], which has no finding.
fn emitted((sources, program, mut diagnostics): (SourceMap, Program, Diagnostics)) -> Output {
    assert!(
        !diagnostics.has_errors(),
        "{}",
        render::to_string(&sources, &diagnostics)
    );
    let lowered = hgl_lower::Lowered::of(&program, &hgl_lower::Limits::default(), &mut diagnostics);
    let output = transpile_for(&lowered, &runtime::provides, None, &mut diagnostics);
    assert!(
        diagnostics.is_empty(),
        "{}",
        render::to_string(&sources, &diagnostics)
    );
    output
}

/// UNIT-1, GEN-2: inspect source units linked into the named test.
fn linked_units(
    fixture: (SourceMap, Program, Diagnostics),
    test_name: &str,
) -> Vec<(String, String)> {
    let output = emitted(fixture);
    let test = output
        .tests
        .iter()
        .find(|test| test.name == test_name)
        .unwrap();
    assert!(test.blocked.is_none(), "{:?}", test.blocked);
    let executable = &output.executables[test.executable.expect("runnable test")];
    executable
        .units
        .iter()
        .map(|&index| &output.units[index])
        .map(|unit| {
            let source = output
                .files
                .iter()
                .find(|file| file.path == unit.source)
                .expect("source of linked unit");
            (unit.module.clone(), source.text.clone())
        })
        .collect()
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

/// NATIVE-1, UNIT-3, UNIT-10: the private name is absent from the prelude.
#[test]
fn a_program_cannot_call_the_private_set_lookup() {
    let (sources, _, diagnostics) = read(
        "module core part private_checks\n",
        "module m\nconst fn probe(xs: set<str>) -> bool => _set_has(xs, \"a\")\n",
    );
    assert!(
        diagnostics.as_slice().iter().any(|d| {
            let file = sources.file(d.primary.file);
            file.name() == "m.hgl" && d.code.as_str() == "name.unknown"
        }),
        "{}",
        render::to_string(&sources, &diagnostics)
    );
}

/// NATIVE-7, IDX-4, SET-1, COLL-3, COLL-8, COLL-11, CORE-11, TEN-8, FMT-4:
/// call each provider directly. MAP-4, MAP-11: the callback receives its
/// `any` key from the dictionary and passes it to the private lookup.
/// CAP-6, CRUN-8: only the recorder bypasses the runtime key check.
#[test]
fn private_calls_bind_the_value_providers() {
    let fixture = read(
        r#"module core part private_checks
export const fn keys_held<K, V>(book: dict<K, V>) -> set<K> => _dict_keys(book)
export const fn contains_key<T>(members: set<T>, key: T) -> bool => _set_has(members, key)
export const fn inserted(input: set<i64>, member: i64) -> set<i64> {
    var values = input
    _set_insert(values, member)
    return values
}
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
const fn held_key(key: any, member: any) -> bool => contains_key({member,}, key)

test providers {
    let book: dict<str, i64?> = {"held": null}
    let fallback: i64? = 7
    assert get(book, "held", fallback) == null
    let expected: set<str> = {"held",}
    assert keys_held(book) == expected
    assert contains_key(expected, "held")
    let key: any = "held"
    let pairs: dict<any, any> = {key: key}
    assert map(held_key, pairs)[key]
    let initial: set<i64> = {1,}
    let expected_members: set<i64> = {1, 2}
    assert inserted(initial, 1) == initial
    assert inserted(initial, 2) == expected_members
    assert len(initial) == 1
    assert rolling_code(Rolling.preceding) == 2
    debug_print("{:x} {label}", 15, label: "hex")
    assert eval saved(input: [1]) == [1]
}
"#,
    );
    let units = linked_units(fixture, "providers");
    let core: Vec<_> = units
        .iter()
        .filter(|(module, _)| module == "core")
        .map(|(_, source)| source.as_str())
        .collect();
    for call in [
        "::hglrt::get_dict_result<::hgraph::Str, ::std::optional<::hgraph::Int>>",
        "::hglrt::keys_dict_K__V_<::hgraph::Str, ::std::optional<::hgraph::Int>>",
        "::hglrt::has_set_T__T<::hgraph::Str>",
        "::hglrt::has_set_T__T<::hglrt::any>",
        "::hglrt::insert_set_member",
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
    let output = emitted(read(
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
    ));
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

/// COLL-1, CORE-11, OPS-14, FN-6: direct size calls bind their providers
/// in value code and when lifted. A program's more specific len stays public.
#[test]
fn private_lengths_keep_their_providers_when_lifted() {
    let fixture = read(
        r#"module core part private_lengths
export const fn set_size(xs: set<i64>) -> i64 => _set_len(xs)
export const fn dict_size(xs: dict<str, i64>) -> i64 => _dict_len(xs)
export fn sample_size(xs: rolling_window<i64, 3, 1>) -> i64 => _list_len(xs)
"#,
        r#"module m
impl const fn len(values: list<i64>) -> i64 => 99
fn sampled(x: i64) -> rolling_window<i64, 3, 1> { when { return x } }
fn counted(x: i64) -> i64 => sample_size(sampled(x))
const fn list_order(xs: list<i64>, ys: list<i64>) -> CmpResult => xs <=> ys
const fn program_size(xs: list<i64>) -> i64 => len(xs)
test sizes {
    let xs: list<i64> = [9, 8]
    let ys: list<i64> = [1, 2, 3]
    let members: set<i64> = {1, 2}
    let book: dict<str, i64> = {"a": 1}
    assert program_size(xs) == 99
    assert set_size(members) == 2
    assert dict_size(book) == 1
    assert list_order(xs, ys) == CmpResult.less
    assert eval counted([1, 2, 3, 4]) == [1, 2, 3, 3]
}
"#,
    );
    let units = linked_units(fixture, "sizes");
    let core = units
        .iter()
        .filter(|(module, _)| module == "core")
        .map(|(_, source)| source.as_str())
        .collect::<String>();
    for call in [
        "::hglrt::len_list_T_<::hgraph::Int>",
        "::hglrt::len_set_T_<::hgraph::Int>",
        "::hglrt::len_dict_K__V_<::hgraph::Str, ::hgraph::Int>",
        "::hglrt::borrow_window(",
    ] {
        assert!(core.contains(call), "missing {call}");
    }
    let comparison = units
        .iter()
        .find(|(module, source)| {
            module == "core"
                && source.contains("order_of_counts_hgl(")
                && source.contains("::hglrt::len_list_T_<::hgraph::Int>")
        })
        .expect("linked collection comparison with its size calculation");
    assert!(
        comparison
            .1
            .matches("::hglrt::len_list_T_<::hgraph::Int>(")
            .count()
            >= 2
    );
    assert!(!comparison.1.contains("list_length_hgl"));
    let calls = units
        .iter()
        .filter(|(module, _)| module != "core")
        .map(|(_, source)| source.as_str())
        .collect::<String>();
    for candidate in ["::c_::i_::compare", "::c_::len_1list_1i64_1_1hgl_d"] {
        assert!(calls.contains(candidate), "missing {candidate}");
    }
}

/// FN-20, COLL-1, CORE-11: the constant reader also knows private lengths.
#[test]
fn private_lengths_are_read_in_expectations() {
    let (sources, _, diagnostics) = read(
        r#"module core part private_length_expectations
errors { "order.floor" }
export const fn singleton(n: i64) -> i64
    expect _list_len([n, 2]) + _set_len({n, 2}) + _dict_len({n: 3, 2: 4}) == 4 raises "order.floor"
=> n
"#,
        "module m\nconst fn bad() -> i64 => singleton(3)\n",
    );
    assert!(
        diagnostics.as_slice().iter().any(|d| {
            let file = sources.file(d.primary.file);
            d.category == Category::Constraint
                && d.code.as_str() == "order.floor"
                && file.name() == "m.hgl"
                && file.slice(d.primary.span) == "singleton(3)"
        }),
        "{}",
        render::to_string(&sources, &diagnostics)
    );
}
