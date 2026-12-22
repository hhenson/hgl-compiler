//! The provider header and stub of a module's native value functions
//! (NATIVE-4, NATIVE-7, #2353).
//!
//! The headers are written out whole here. A library commits them, and a
//! later compiler compares them byte for byte: a change to one of these
//! texts is a new `provider::FORMAT`, never an edit of the test alone.

use hgl_diagnostics::Diagnostics;
use hgl_hgraph::provider::{FORMAT, Provider, marked, no_provider, providers};

use super::analysed;

/// The providers of `files`, and what was reported, each as
/// `file:line:column message`.
fn provided(files: &[(&str, &str)]) -> (Vec<Provider>, Vec<String>) {
    let (sources, program, _) = analysed(files);
    let mut diagnostics = Diagnostics::new();
    let found = providers(&program, &mut diagnostics);
    let reported = diagnostics
        .as_slice()
        .iter()
        .map(|diagnostic| {
            let source = sources.file(diagnostic.primary.file);
            let place = source.line_col(diagnostic.primary.span.start);
            format!("{}:{place} {}", source.name(), diagnostic.message)
        })
        .collect();
    (found, reported)
}

/// NATIVE-7: each type in scope, as a parameter and as a result, alone, as
/// a nullable and as a growing list.
#[test]
fn a_header_declares_each_type_in_scope() {
    let (found, reported) = provided(&[(
        "kinds.hgl",
        "module demo.kinds\n\
         native const fn i(a: i64, b: list<i64>, c: i64?) -> i64\n\
         export native const fn f(a: f64) -> f64?\n\
         native const fn b(a: bool) -> list<bool>\n\
         native const fn s(a: str, b: str?) -> str\n\
         native const fn y(a: bytes) -> bytes?\n\
         native const fn d(a: date) -> date\n\
         native const fn t(a: time) -> time\n\
         native const fn dt(a: datetime) -> datetime?\n\
         native const fn du(a: duration?) -> list<duration>\n\
         native const fn _none_() -> i64\n\
         native const fn u(a: list<str, unbounded>) -> list<str>\n",
    )]);
    assert_eq!(reported, [""; 0]);
    let [provider] = found.as_slice() else {
        panic!("one module has a provider: {found:?}");
    };
    assert_eq!(provider.header, "demo/kinds.hpp");
    assert_eq!(provider.source, "demo/kinds.cpp");
    assert_eq!(
        provider.text,
        "\
// Written by hgl prepare, format 1: the provider of module demo.kinds for hgraph. Do not edit.
#pragma once

#include <hglrt/values.h>
#include <hgraph/types/primitive_types.h>
#include <hgraph/util/date_time.h>
#include <optional>

namespace hgl_native::demo_hgl::kinds_hgl::n_
{
::hgraph::Int i_hgl(::hgraph::Int a_hgl, const ::hglrt::list<::hgraph::Int>& b_hgl, ::std::optional<::hgraph::Int> c_hgl);
::std::optional<::hgraph::Float> f_hgl(::hgraph::Float a_hgl);
::hglrt::list<::hgraph::Bool> b_hgl(::hgraph::Bool a_hgl);
::hgraph::Str s_hgl(const ::hgraph::Str& a_hgl, const ::std::optional<::hgraph::Str>& b_hgl);
::std::optional<::hgraph::Bytes> y_hgl(const ::hgraph::Bytes& a_hgl);
::hgraph::Date d_hgl(::hgraph::Date a_hgl);
::hgraph::Time t_hgl(::hgraph::Time a_hgl);
::std::optional<::hgraph::DateTime> dt_hgl(::hgraph::DateTime a_hgl);
::hglrt::list<::hgraph::TimeDelta> du_hgl(::std::optional<::hgraph::TimeDelta> a_hgl);
::hgraph::Int _1none_1_1hgl();
::hglrt::list<::hgraph::Str> u_hgl(const ::hglrt::list<::hgraph::Str>& a_hgl);
}
"
    );
    assert_eq!(marked(provider.text.as_bytes()), Some(FORMAT));
    assert_eq!(
        provider.stub,
        "\
// The provider of module demo.kinds for hgraph. hgl prepare wrote this file once and
// does not change it. Define here each function kinds.hpp declares.
#include \"kinds.hpp\"

namespace hgl_native::demo_hgl::kinds_hgl::n_
{
}
"
    );
}

/// Each module has its own header, which includes only what it names. The
/// parts of one module share one, in source order, and an implementation
/// part adds nothing (NATIVE-2). A module of no native has none.
#[test]
fn each_module_has_its_own_header() {
    let (found, reported) = provided(&[
        (
            "a.hgl",
            "module demo\nnative const fn later(value: i64) -> i64\n",
        ),
        (
            "b.hgl",
            "module demo part more\n\
             native const fn later(value: i64) -> i64 {}\n\
             native const fn text(value: i64) -> i64\n",
        ),
        ("c.hgl", "module demo.text\nnative const fn day() -> date\n"),
        ("d.hgl", "module plain\nconst fn one() -> i64 { 1 }\n"),
    ]);
    assert_eq!(reported, [""; 0]);
    let texts: Vec<_> = found
        .iter()
        .map(|provider| (provider.header.as_str(), provider.text.as_str()))
        .collect();
    assert_eq!(
        texts,
        [
            (
                "demo.hpp",
                "\
// Written by hgl prepare, format 1: the provider of module demo for hgraph. Do not edit.
#pragma once

#include <hgraph/types/primitive_types.h>

namespace hgl_native::demo_hgl::n_
{
::hgraph::Int later_hgl(::hgraph::Int value_hgl);
::hgraph::Int text_hgl(::hgraph::Int value_hgl);
}
"
            ),
            (
                "demo/text.hpp",
                "\
// Written by hgl prepare, format 1: the provider of module demo.text for hgraph. Do not edit.
#pragma once

#include <hgraph/util/date_time.h>

namespace hgl_native::demo_hgl::text_hgl::n_
{
::hgraph::Date day_hgl();
}
"
            ),
        ]
    );
    let functions: Vec<_> = found[0]
        .functions
        .iter()
        .map(|function| function.name.as_str())
        .collect();
    assert_eq!(functions, ["later", "text"]);
}

/// A native outside the slice is reported by name, with what keeps it out,
/// and the rest of its module is written. What a refused native names is
/// not included.
#[test]
fn a_native_not_written_yet_is_reported_and_left_out() {
    let (found, reported) = provided(&[(
        "mixed.hgl",
        "module mixed\n\
         native type Handle\n\
         struct Pair { a: i64 }\n\
         operator weld(a: Pair, b: Pair) -> Pair\n\
         native impl const fn weld(a: Pair, b: Pair) -> Pair\n\
         native const fn good(value: i64) -> i64\n\
         native fn tick(value: i64) -> i64\n\
         native const fn same<T>(value: T) -> T\n\
         native const fn change(var value: i64)\n\
         native const fn change_it(var value: i64) -> i64\n\
         native const fn tuned{mode: i64}(value: i64) -> i64\n\
         native const fn pair(day: date, value: Pair) -> i64\n\
         native const fn fixed(value: list<i64, 2>) -> i64\n\
         native const fn nested(value: list<i64?>) -> i64\n\
         native const fn fails(value: i64) -> result<i64, error>\n\
         native const fn zone(value: timezone) -> i64\n",
    )]);
    let of = |place: &str, what: &str| {
        format!(
            "mixed.hgl:{place} the hgraph target does not write a provider of the native {what} yet"
        )
    };
    assert_eq!(
        reported,
        [
            of("2:13", "type `Handle`"),
            of("5:22", "candidate `weld`"),
            of("7:11", "function `tick` (temporal)"),
            of("8:17", "function `same` (generic)"),
            of("9:17", "function `change` (a `var` parameter, `value`)"),
            of("10:17", "function `change_it` (a `var` parameter, `value`)"),
            of(
                "11:17",
                "function `tuned` (a configuration parameter, `mode`)"
            ),
            of("12:17", "function `pair` (a value of `Pair`)"),
            of("13:17", "function `fixed` (a value of `list<i64, 2>`)"),
            of("14:17", "function `nested` (a value of `list<i64?>`)"),
            of(
                "15:17",
                "function `fails` (a value of `result<i64, error>`)"
            ),
            of("16:17", "function `zone` (a value of `timezone`)"),
        ]
    );
    let [provider] = found.as_slice() else {
        panic!("one module has a provider: {found:?}");
    };
    assert_eq!(
        provider.text,
        "\
// Written by hgl prepare, format 1: the provider of module mixed for hgraph. Do not edit.
#pragma once

#include <hgraph/types/primitive_types.h>

namespace hgl_native::mixed_hgl::n_
{
::hgraph::Int good_hgl(::hgraph::Int value_hgl);
}
"
    );
}

/// The whole first line is the mark, of any format, module and line end. A
/// comment of the author's that starts as it does is none, nor is one that
/// names what no module can be called (LEX-1).
#[test]
fn only_a_whole_first_line_is_the_mark() {
    let line = "// Written by hgl prepare, format 7: the provider of module a.b_1 for hgraph. \
                Do not edit.";
    for text in [
        line.to_string(),
        format!("{line}\n"),
        format!("{line}\r\nint x;"),
    ] {
        assert_eq!(marked(text.as_bytes()), Some(7), "{text:?}");
    }
    for text in [
        String::new(),
        "// Written by hgl prepare, format notes follow".to_string(),
        "// Written by hgl prepare, format 7".to_string(),
        format!(" {line}"),
        format!("{line} Really."),
        format!("\n{line}"),
        line.replace("format 7", "format x"),
        line.replace("format 7", "format +7"),
        line.replace("a.b_1", "a..b"),
        line.replace("a.b_1", ""),
        line.replace("a.b_1", "a.1"),
        line.replace("a.b_1", "1a.b"),
        line.replace("a.b_1", "a._"),
        line.replace("a.b_1", "a.fn"),
        line.replace("format 7", "format 0"),
        line.replace("hgraph", "other"),
    ] {
        assert_eq!(marked(text.as_bytes()), None, "{text:?}");
    }
    assert_eq!(marked(b"\xff\n"), None);
}

/// NATIVE-7, FN-6: a call, plain or lifted, is of the provider's function.
/// Its unit includes the author's header, and the executables that need the
/// provider link it.
#[test]
fn a_call_is_of_the_providers_function() {
    let (_, program, mut diagnostics) = analysed(&[
        (
            "words.hgl",
            "module demo.words\n\
             export native const fn trim(value: str, by: i64 = 1) -> str\n\
             native fn later(value: i64) -> i64\n\
             native const fn many(values: ...i64) -> i64\n",
        ),
        (
            "app.hgl",
            "module demo.app\n\
             use demo.words::{trim}\n\
             fn trimmed(value: str) -> str { return trim(value) }\n\
             test calls { assert trim(\"a\") == \"a\" }\n\
             test lifts { assert eval trimmed(value: [\"a\"]) == [\"a\"] }\n",
        ),
        (
            "alone.hgl",
            "module demo.alone\ntest nothing { assert true }\n",
        ),
    ]);
    let before = diagnostics.as_slice().len();
    let lowered = hgl_lower::lower(&program, hgl_hgraph::CALLABLE_LIMITS, &mut diagnostics);
    let name = |_| "m.hgl".to_string();
    let root = |_| Ok("/lib/native/hgraph".to_string());
    let output = hgl_hgraph::transpile(&lowered, &name, &root, &mut diagnostics);
    assert_eq!(diagnostics.as_slice().len(), before, "{diagnostics:?}");

    let [native] = output.providers.as_slice() else {
        panic!("one module has a provider: {:?}", output.providers);
    };
    assert_eq!(native.header(), "/lib/native/hgraph/demo/words.hpp");
    assert_eq!(native.source(), "/lib/native/hgraph/demo/words.cpp");
    let [function] = native.provider.functions.as_slice() else {
        panic!("only `trim` is written: {native:?}");
    };
    assert_eq!(
        function.symbol,
        "_ZN10hgl_native8demo_hgl9words_hgl2n_8trim_hgl"
    );
    let file = |path: &str| {
        let found = output.files.iter().find(|file| file.path == path);
        &found.unwrap_or_else(|| panic!("{path} is written")).text
    };
    let unit = file("modules/mod-demo-app.cpp");
    // LIB-15f: the author's own header, and none written in its place.
    let included = format!(
        "//   {}\n#include \"/lib/native/hgraph/demo/words.hpp\"\n",
        function.prototype
    );
    assert!(unit.contains(&included), "{unit}");
    assert!(output.files.iter().all(|file| !file.path.contains("prov-")));
    let call = "::hgl_native::demo_hgl::words_hgl::n_::trim_hgl(";
    assert!(unit.matches(call).count() >= 2, "{unit}");
    assert!(file(&native.check).contains(&included));
    assert!(file(&native.check).contains(&format!("= &{};\n", call.trim_end_matches('('))));
    let linked: Vec<_> = output
        .executables
        .iter()
        .map(|executable| (executable.module.as_str(), executable.providers.as_slice()))
        .collect();
    assert_eq!(linked, [("demo.alone", &[][..]), ("demo.app", &[0])]);
}

/// NATIVE-7, LIB-12: a call of a native with no provider is not written,
/// and says why. Its declaration alone is no reason to report.
#[test]
fn a_call_with_no_provider_says_why() {
    let source = "module demo.words\n\
         native const fn trim(value: str) -> str\n\
         native const fn flags(value: set<i64>) -> i64\n\
         test calls { assert trim(\"a\") == \"a\" }\n\
         test other { assert flags([1]) == 1 }\n";
    for (given, wanted) in [
        (
            true,
            "`trim` (a source root given has no hgl.toml to keep its provider beside) yet",
        ),
        (false, "`flags` (a value of `set<i64>`) yet"),
    ] {
        let (_, program, mut diagnostics) = analysed(&[("m.hgl", source)]);
        let lowered = hgl_lower::lower(&program, hgl_hgraph::CALLABLE_LIMITS, &mut diagnostics);
        let root = |at| {
            if given {
                no_provider(at)
            } else {
                Ok("/lib".to_string())
            }
        };
        let name = |_| "m.hgl".to_string();
        let output = hgl_hgraph::transpile(&lowered, &name, &root, &mut diagnostics);
        assert!(
            diagnostics
                .as_slice()
                .iter()
                .any(|diagnostic| diagnostic.message.ends_with(wanted)),
            "{wanted}: {diagnostics:?}"
        );
        let runs = output.tests.iter().filter(|test| test.blocked.is_none());
        assert_eq!(runs.count(), usize::from(!given));
    }
}
