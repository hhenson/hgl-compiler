//! Natives of a core that the list of operations does not know (NATIVE-7):
//! a program can hold another core than the pinned one, and the caller of the
//! emitter says what its runtime provides.

use hgl_analyser::CORE_FILES;
use hgl_hgraph::runtime;

/// The bundled core with `\n` line ends, which a checkout can give as `\r\n`.
fn core() -> impl Iterator<Item = (&'static str, String)> {
    let files = CORE_FILES.into_iter();
    files.map(|(name, text)| (name, text.replace("\r\n", "\n")))
}

/// The C++ of `user` and what is reported, with the bundled core after each
/// replacement of `patches`, a part `extra` of it, and a runtime that has
/// `supplied` beside what the bundled one has.
pub(super) fn emitted(
    patches: &[(&str, &str)],
    extra: &str,
    user: &str,
    supplied: &[&str],
) -> (String, Vec<String>) {
    let patched = |text| {
        let patches = patches.iter();
        patches.fold(text, |text: String, (from, to)| text.replace(from, to))
    };
    let core: Vec<_> = core().map(|(name, text)| (name, patched(text))).collect();
    let extra = format!("module core part extra\n{extra}\n");
    let files = core.iter().map(|(name, text)| (*name, text.as_str()));
    let files = files.chain([("extra.hgl", extra.as_str()), ("m.hgl", user)]);
    let read = super::accepted(super::read_program(files));
    let provides = |name: &str| supplied.contains(&name) || runtime::provides(name);
    let emitted = super::emit_analysed(read, &provides, false);
    let files = emitted.output.files.into_iter();
    (files.map(|file| file.text).collect(), emitted.reported)
}

const VALUE: &str = "export operator probe<T>(value: T) -> T
native impl const fn probe(value: i64) -> i64";
const WIRED: &str = "export operator probe<T>(value: T) -> T
native impl fn probe(value: i64) -> i64";

/// NATIVE-7: the runtime given is asked for a candidate that the list does
/// not know, one that value code calls and one that a graph wires.
#[test]
fn a_supplied_candidate_is_called_and_wired() {
    for (core, user, name, refused) in [
        (
            VALUE,
            "module m\nconst fn f(x: i64) -> i64 => probe(x)\n",
            "probe_i64",
            "probe(i64)",
        ),
        (
            WIRED,
            "module m\nfn f(x: i64) -> i64 => probe(x)\n",
            "wire_probe_i64",
            "this call of connections",
        ),
    ] {
        let (text, reported) = emitted(&[], core, user, &[name]);
        assert_eq!(reported, Vec::<String>::new());
        assert!(text.contains(&format!("::hglrt::{name}(")), "{name}");
        let (_, reported) = emitted(&[], core, user, &[]);
        assert!(
            reported.iter().any(|said| said.contains(refused)),
            "{reported:?}"
        );
    }
}

/// NATIVE-1: the library's names are for core's natives alone.
#[test]
fn a_candidate_outside_core_is_not_the_librarys() {
    let user = format!(
        "module m\n{}\nconst fn f(x: i64) -> i64 => probe(x)\n",
        VALUE.replace("export ", "")
    );
    let (text, reported) = emitted(&[], "", &user, &["probe_i64"]);
    assert!(!text.contains("::hglrt::probe_i64("));
    assert!(
        reported.iter().any(|said| said.contains("probe(i64)")),
        "{reported:?}"
    );
}

/// NATIVE-7: the library's `fn_weekend` gives a `bool`. A core that declares
/// `weekend` to give an `i64` does not get it by its name, whoever says that
/// the runtime has it.
#[test]
fn a_known_native_with_other_types_is_reported() {
    let (text, reported) = emitted(
        &[("weekend(", "weekend_day(")],
        "export native const fn weekend(day: date) -> i64",
        "module m\nconst fn f(day: date) -> i64 => weekend(day)\n",
        &["fn_weekend", "fn_weekend_day"],
    );
    assert!(!text.contains("::hglrt::fn_weekend("));
    assert!(
        reported.iter().any(|said| said.contains("`weekend`")),
        "{reported:?}"
    );
}

/// GEN-5, TEN-8: only core's private `rolling_number` binds to `convert_E`.
#[test]
fn an_exported_function_is_asked_for_by_its_own_name() {
    let patch = [(
        "native const fn rolling_number",
        "export native const fn rolling_number",
    )];
    let user = "module m\nconst fn f(x: Rolling) -> i64 => rolling_number(x)\n";
    let (text, reported) = emitted(&patch, "", user, &["fn_rolling_number"]);
    assert_eq!(reported, Vec::<String>::new());
    assert!(text.contains("::hglrt::fn_rolling_number("));
    let (_, reported) = emitted(&patch, "", user, &[]);
    assert!(
        reported
            .iter()
            .any(|said| said.contains("`rolling_number`")),
        "{reported:?}"
    );
}

/// CAP-2: the bundled library has `log_message` for a core that declares it
/// native.
#[test]
fn a_native_log_message_is_the_librarys() {
    let (_, text) = core()
        .find(|(_, text)| text.contains("export const fn log_message("))
        .unwrap();
    let from = text.find("export const fn log_message(").unwrap();
    let end = from + text[from..].find("\n}\n").unwrap() + 2;
    let written = &text[from..end];
    let head =
        written[..written.find(" {").unwrap()].replace("export const", "export native const");
    let (text, reported) = emitted(
        &[(written, &head)],
        "",
        "module m\nfn f(x: i64) -> i64 {
    inject logger
    when {
        log_message(logger, .info, \"seen\")
        return x
    }\n}\n",
        &[],
    );
    assert_eq!(reported, Vec::<String>::new());
    assert!(text.contains("::hglrt::fn_log_message("));
}

/// TYPE-2, LEX-12: the bundled library has the natives of core's conversions
/// to a time and in a zone, for a core that declares them (hgl_core#1046).
#[test]
fn the_natives_of_conversions_in_a_zone_are_the_librarys() {
    let (text, reported) = emitted(
        &[],
        "native const fn time_after_midnight(since: duration) -> time
native const fn zoned_at(instant: datetime, zone: timezone) -> zoned_datetime
native const fn zoned_from_local(local: civil_datetime, zone: timezone) -> zoned_datetime
native const fn zoned_instant(value: zoned_datetime) -> datetime
native const fn zoned_zone(value: zoned_datetime) -> timezone
native const fn timezone_name(zone: timezone) -> str
native const fn timezone_named(name: str) -> result<timezone, error>
export const fn clock(since: duration) -> time => time_after_midnight(since)
export const fn at_zone(at: datetime, zone: timezone) -> zoned_datetime => zoned_at(at, zone)
export const fn from_local(at: civil_datetime, zone: timezone) -> zoned_datetime =>
    zoned_from_local(at, zone)
export const fn instant_of(value: zoned_datetime) -> datetime => zoned_instant(value)
export const fn zone_name(value: zoned_datetime) -> str => timezone_name(zoned_zone(value))
export const fn find_zone(name: str) -> result<timezone, error> => timezone_named(name)",
        "module m
const fn a(since: duration) -> time => clock(since)
const fn b(at: datetime, zone: timezone) -> zoned_datetime => at_zone(at, zone)
const fn c(at: civil_datetime, zone: timezone) -> zoned_datetime => from_local(at, zone)
const fn d(value: zoned_datetime) -> datetime => instant_of(value)
const fn e(value: zoned_datetime) -> str => zone_name(value)
const fn f(name: str) -> result<timezone, error> => find_zone(name)
",
        &[],
    );
    assert_eq!(reported, Vec::<String>::new());
    for name in [
        "time_after_midnight",
        "zoned_at",
        "zoned_from_local",
        "zoned_instant",
        "zoned_zone",
        "timezone_name",
        "timezone_named",
    ] {
        assert!(text.contains(&format!("::hglrt::fn_{name}(")), "{name}");
    }
}

/// NATIVE-7: a call gives the library's function each generic argument of the
/// declaration. A declaration with one that the library's does not take is
/// reported, be it called by name, as a candidate or wired, and not left to
/// the C++ compiler.
#[test]
fn a_generic_argument_that_the_library_does_not_take_is_reported() {
    for (patch, extra, user, provider, refused) in [
        (
            None,
            "export native const fn timezone_name<const N: i64>(zone: timezone) -> str",
            "const fn f(zone: timezone) -> str => timezone_name<1>(zone)",
            "fn_timezone_name",
            "`timezone_name`",
        ),
        (
            Some((
                "native impl const fn sqrt(value: f64)",
                "native impl const fn sqrt<const N: i64 = 1>(value: f64)",
            )),
            "",
            "const fn f(x: f64) -> f64 => sqrt(x)",
            "sqrt_f64",
            "sqrt(f64)",
        ),
        (
            Some((
                "native impl fn keys<K, V>(",
                "native impl fn keys<K, V, const N: i64 = 1>(",
            )),
            "",
            "fn f(x: dict<str, i64>) -> set<str> => keys(x)",
            "wire_keys_dict_K__V_",
            "this call of connections",
        ),
    ] {
        if let Some((from, _)) = patch {
            assert!(core().any(|(_, text)| text.contains(from)), "{from}");
        }
        let user = format!("module m\n{user}\n");
        let (text, reported) = emitted(patch.as_slice(), extra, &user, &[provider]);
        assert!(!text.contains(&format!("::hglrt::{provider}")), "{text}");
        assert!(
            reported.iter().any(|said| said.contains(refused)),
            "{reported:?}"
        );
    }
}

/// GEN-8, NATIVE-7: a type parameter is what stands at its position. A core
/// that spells `V` of `append` as `T` declares the same operation. One that
/// gives it other types does not, however it spells them.
#[test]
fn a_type_parameter_has_any_name() {
    let user = "module m
const fn f(x: i64) -> list<i64> {
    var xs = [x]
    append(xs, 1)
    return xs
}
";
    let renamed = [
        (
            "V: The type of the list's entries.",
            "T: The type of the list's entries.",
        ),
        (
            "fn append<V>(var values: list<V>, item: V)",
            "fn append<T>(var values: list<T>, item: T)",
        ),
    ];
    let (text, reported) = emitted(&renamed, "", user, &[]);
    assert_eq!(reported, Vec::<String>::new());
    assert!(text.contains("::hglrt::fn_append<::hgraph::Int>("));
    let (_, reported) = emitted(
        &[("append(", "append_to("), ("append<V>(", "append_to<V>(")],
        "export native const fn append<T>(var values: list<T>, item: i64)",
        user,
        &["fn_append", "fn_append_to"],
    );
    assert!(
        reported.iter().any(|said| said.contains("`append`")),
        "{reported:?}"
    );
}

/// FN-18, NATIVE-7: a function that is no candidate takes its parameters as
/// declared, those of the braces first. Its types are compared in that order.
#[test]
fn a_function_takes_its_braces_first() {
    let (text, reported) = emitted(
        &[("moved(", "moved_by(")],
        "export native const fn moved{day: date}(by: tenor) -> date",
        "module m\nconst fn f(d: date, step: tenor) -> date => moved{day: d}(step)\n",
        &["fn_moved_by"],
    );
    assert_eq!(reported, Vec::<String>::new());
    let call = text.split("::hglrt::fn_moved(").nth(1).unwrap();
    let (day, by) = (call.find("d_hgl"), call.find("step"));
    assert!(day.is_some() && day < by, "{}", &call[..80.min(call.len())]);
}
