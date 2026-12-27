//! Natives of a core that the list of operations does not know (NATIVE-7):
//! a program can hold another core than the pinned one, and the caller of the
//! emitter says what its runtime provides.

use hgl_analyser::CORE_FILES;
use hgl_diagnostics::render;
use hgl_hgraph::{CALLABLE_LIMITS, RETURNING_PASSES, runtime, transpile_for};

/// The C++ of `user` and what is reported, with the bundled core after each
/// replacement of `patches`, a part `extra` of it, and a runtime that has
/// `supplied` beside what the bundled one has.
fn emitted(
    patches: &[(&str, &str)],
    extra: &str,
    user: &str,
    supplied: &[&str],
) -> (String, Vec<String>) {
    let core = CORE_FILES.map(|(name, text)| {
        let patched = patches
            .iter()
            .fold(text.to_string(), |text, (from, to)| text.replace(from, to));
        (name, patched)
    });
    let extra = format!("module core part extra\n{extra}\n");
    let files = core.iter().map(|(name, text)| (*name, text.as_str()));
    let files = files.chain([("extra.hgl", extra.as_str()), ("m.hgl", user)]);
    let (sources, program, mut diagnostics) = super::read_program(files);
    assert!(
        !diagnostics.has_errors(),
        "{}",
        render::to_string(&sources, &diagnostics)
    );
    let before = diagnostics.len();
    let lowered = hgl_lower::lower(
        &program,
        CALLABLE_LIMITS,
        RETURNING_PASSES,
        &mut diagnostics,
    );
    let provides = |name: &str| supplied.contains(&name) || runtime::provides(name);
    let output = transpile_for(&lowered, &provides, None, &mut diagnostics);
    let text = output.files.into_iter().map(|file| file.text).collect();
    let reported = diagnostics.as_slice()[before..]
        .iter()
        .map(|diagnostic| diagnostic.message.clone())
        .collect();
    (text, reported)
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
    let (_, text) = CORE_FILES
        .iter()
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
