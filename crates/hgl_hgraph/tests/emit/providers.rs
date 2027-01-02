//! The provider header and stub of a module's native value functions and
//! native adaptors (NATIVE-4, NATIVE-7, SVC-30, #2353, #2357).
//!
//! The headers are written out whole here. A library commits them, and a
//! later compiler compares them byte for byte: a change to one of these
//! texts is a new `provider::FORMAT`, never an edit of the test alone.

// Declared here, not in `emit.rs`, which is at its length limit.
mod buffer_pools;
mod bytes_in_blocks;
mod date_parts;

use hgl_diagnostics::Diagnostics;
use hgl_hgraph::provider::{
    Committed, FORMAT, Provider, ProviderFiles, marked, no_provider, providers,
};

use super::analysed;
use super::services::with_providers;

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

/// Providers kept in `/lib`, each header as the latest format has it.
fn kept() -> ProviderFiles<'static> {
    ProviderFiles {
        root: &|_| Ok("/lib".to_string()),
        header: &|_| Committed::Format(FORMAT),
    }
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
// Written by hgl prepare, format 4: the provider of module demo.kinds for hgraph. Do not edit.
#pragma once

#include <hglrt/bytes.h>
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
::std::optional<::hglrt::bytes> y_hgl(const ::hglrt::bytes& a_hgl);
::hgraph::Date d_hgl(::hgraph::Date a_hgl);
::hgraph::Time t_hgl(::hgraph::Time a_hgl);
::std::optional<::hgraph::DateTime> dt_hgl(::hgraph::DateTime a_hgl);
::hglrt::list<::hgraph::TimeDelta> du_hgl(::std::optional<::hgraph::TimeDelta> a_hgl);
::hgraph::Int _1none_1_1hgl();
::hglrt::list<::hgraph::Str> u_hgl(const ::hglrt::list<::hgraph::Str>& a_hgl);
}
"
    );
    assert_eq!(marked(provider.text.as_bytes()), Some(4));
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
         native type Handle { zone: timezone }\n\
         struct Pair { a: timezone }\n\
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
         native const fn zone(value: timezone) -> i64\n\
         native const fn lend(var target: endpoint<i64>, value: i64)\n",
    )]);
    let of = |place: &str, what: &str| {
        format!(
            "mixed.hgl:{place} the hgraph target does not write a provider of the native {what} yet"
        )
    };
    assert_eq!(
        reported,
        [
            of(
                "2:13",
                "type `Handle` (whose `zone` is a value of `timezone`)"
            ),
            of("5:22", "candidate `weld`"),
            of("7:11", "function `tick` (temporal)"),
            of(
                "8:17",
                "function `same` (a parameter of a generic type, `value`)"
            ),
            of("9:17", "function `change` (a `var` parameter, `value`)"),
            of("10:17", "function `change_it` (a `var` parameter, `value`)"),
            of(
                "11:17",
                "function `tuned` (a configuration parameter, `mode`)"
            ),
            of(
                "12:17",
                "function `pair` (a value of `Pair`, whose `a` is `timezone`)"
            ),
            of("13:17", "function `fixed` (a value of `list<i64, 2>`)"),
            of("14:17", "function `nested` (a value of `list<i64?>`)"),
            of(
                "15:17",
                "function `fails` (a value of `result<i64, error>`)"
            ),
            of("16:17", "function `zone` (a value of `timezone`)"),
            // FN-15: an output for the function to write (#1051).
            of("17:17", "function `lend` (a `var` parameter, `target`)"),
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

/// NATIVE-7: a generic function is one for every type, and takes the description
/// of each before its own parameters. The rest of what can be generic is left out.
#[test]
fn a_header_gives_a_generic_function_descriptions() {
    let (found, reported) = provided(&[(
        "shapes.hgl",
        "module demo.shapes\n\
         struct Point { x: i64 }\n\
         native const fn outline<R>() -> str requires R in struct\n\
         native const fn both<A, B>(left: str, at: Point) -> i64\n\
         native const fn made<R>(line: str) -> R\n\
         native const fn each<R>(values: list<R>) -> i64\n\
         native const fn sized<const n: i64>() -> i64\n\
         native const fn all<...Ts>() -> i64\n",
    )]);
    let of = |place: &str, what: &str| {
        format!(
            "shapes.hgl:{place} the hgraph target does not write a provider of the native \
             function {what} yet"
        )
    };
    assert_eq!(
        reported,
        [
            of("5:17", "`made` (a generic result, `R`)"),
            of("6:17", "`each` (a parameter of a generic type, `values`)"),
            of("7:17", "`sized` (a `const` generic parameter, `n`)"),
            of("8:17", "`all` (a pack, `Ts`)"),
        ]
    );
    let [provider] = found.as_slice() else {
        panic!("one module has a provider: {found:?}");
    };
    let text = &provider.text;
    assert_eq!(marked(text.as_bytes()), Some(7));
    for line in [
        "#include <hglrt/described.h>\n",
        "\n::hgraph::Str outline_hgl(const ::hglrt::description& R_hgl);\n",
        "\n::hgraph::Int both_hgl(const ::hglrt::description& A_hgl, const ::hglrt::description& \
         B_hgl, const ::hgraph::Str& left_hgl, const ::hgl_native::demo_hgl::shapes_hgl::n_::\
         Point_hgl& at_hgl);\n",
    ] {
        assert!(text.contains(line), "{line} in {text}");
    }
}

/// NATIVE-7, TYPE-6, TYPE-9: a call gives a constant of its unit. Each type is
/// described once, and one that holds itself names its own.
#[test]
fn a_call_gives_the_description_of_its_type() {
    let source = "module demo.shapes\n\
         native const fn outline<R>() -> str requires R in struct\n\
         enum Side { buy, sell = 5 }\n\
         struct Node {\n    side: Side = .buy\n    price: atomic<f64>\n    next: Node?\n}\n\
         test one { assert outline<Node>() == outline<Node>() }\n";
    let (said, output) = written(source, kept());
    assert_eq!(said, [""; 0]);
    let unit = output
        .files
        .iter()
        .find(|file| file.text.contains("constinit const ::hglrt::description "))
        .expect("a unit holds the description");
    for (line, count) in [
        ("extern const ::hglrt::description hgl_described_0_;\n", 1),
        (
            "const ::hglrt::description::field hgl_described_0_fields_[] = {\n    \
             {\"side\", hgl_described_1_, true},\n    \
             {\"price\", hgl_described_2_, false},\n    \
             {\"next\", hgl_described_3_, true},\n};\n\
             constinit const ::hglrt::description hgl_described_0_{.kind = \
             ::hglrt::kind::structure, .text = \"Node\", .fields = hgl_described_0_fields_};\n",
            1,
        ),
        ("{.kind = ::hglrt::kind::f64, .text = \"f64\"};\n", 1),
        (
            "hgl_described_3_{.kind = ::hglrt::kind::nullable, .text = \"Node?\", .inner = \
             &hgl_described_0_};\n",
            1,
        ),
        ("    {\"sell\", 5},\n", 1),
        ("outline_hgl>(::hgl_described_0_)", 2),
    ] {
        assert_eq!(
            unit.text.matches(line).count(),
            count,
            "{line} in {}",
            unit.text
        );
    }
}

/// NATIVE-7, TYPE-5, TYPE-9, TYPE-16, TYPE-25.6: nullable fields (including
/// atomic and generic nullable fields) report `has_default = true`, generic
/// struct type arguments strip `atomic<...>` except where used inside `delta`,
/// and reflected `with key {...}` arguments keep declaration order.
#[test]
fn a_description_normalizes_defaults_atomic_arguments_and_keyed_spelling() {
    let source = "module demo.shapes\n\
         native const fn outline<R>() -> str\n\
         struct Leg { qty: i64 }\n\
         struct Fill {\n    price: f64\n    note: str?\n    held: atomic<Leg?>\n}\n\
         struct Box<T> { item: T }\n\
         struct Change<T> { value: delta<T> }\n\
         struct Pair {\n    b: i64\n    a: i64\n}\n\
         const KEYED: Type = type({ var x: set<Pair with key {.a, .b}>\n    x })\n\
         struct Tagged<const K: Type> { x: i64 }\n\
         const fn f() -> str => outline<Fill>()\n\
         const fn g() -> str => outline<Box<i64?>>()\n\
         const fn a() -> str => outline<Box<atomic<Leg>>>()\n\
         const fn a2() -> str => outline<Box<Leg>>()\n\
         const fn c() -> str => outline<Change<atomic<Leg>>>()\n\
         const fn b() -> str => outline<Tagged<KEYED>>()\n";
    let (said, output) = written(source, kept());
    assert_eq!(said, [""; 0]);
    let text: String = output.files.iter().map(|file| file.text.as_str()).collect();
    for expected in [
        "{\"price\", hgl_described_",
        "{\"note\", ",
        "{\"held\", ",
        "{\"value\", ",
        ".text = \"Box<i64?>\"",
        ".text = \"Box<Leg>\"",
        ".text = \"Change<atomic<Leg>>\"",
        ".text = \"Tagged<set<Pair with key {.b, .a}>>\"",
    ] {
        assert!(text.contains(expected), "`{expected}` in {text}");
    }
    assert!(
        !text.contains("Box<atomic<Leg>>"),
        "atomic wrapper remained in {text}"
    );
    assert!(
        !text.contains("delta<Leg>"),
        "delta-aware atomic argument stripped in {text}"
    );
    assert!(
        !text.contains("{.a, .b}"),
        "raw sorted key paths remained in {text}"
    );
    assert_eq!(text.matches(".text = \"Box<Leg>\"").count(), 1, "{text}");
    // Every nullable field (`note`, `held`, and `Box<i64?>.item`) has `has_default = true`.
    assert!(
        text.lines()
            .any(|line| line.contains("{\"price\", ") && line.ends_with(", false},")),
        "{text}"
    );
    for field in ["\"note\"", "\"held\"", "\"item\""] {
        assert!(
            text.lines()
                .any(|line| line.contains(field) && line.ends_with(", true},")),
            "`{field}` default in {text}"
        );
    }
}

/// TIME-9a.1, NATIVE-6, NATIVE-7: a concrete descendant struct made only
/// across a native function or native type property boundary still registers
/// its constant connection form when its abstract parent is wired.
#[test]
fn a_descendant_from_a_native_boundary_registers_its_constant() {
    let source = "module demo.shapes\n\
         export abstract struct Shape { id: i64 }\n\
         export struct Round : Shape { radius: f64 }\n\
         export struct Square : Shape { side: f64 }\n\
         export native const fn load_round() -> Round\n\
         export native type Feed { square: Square }\n\
         fn sink(s: Shape) -> i64 => s.id\n\
         fn from_fn() -> i64 {\n    let s: Shape = load_round()\n    return sink(s)\n}\n\
         fn from_prop(const feed: Feed) -> i64 {\n    let s: Shape = feed.square\n    return sink(s)\n}\n";
    let (said, output) = written(source, kept());
    assert_eq!(said, [""; 0]);
    let text: String = output.files.iter().map(|file| file.text.as_str()).collect();
    assert!(text.contains("::hglrt::given_constant<"), "{text}");
    for leaf in ["Round_hgl>", "Square_hgl>"] {
        assert!(
            text.lines()
                .any(|line| line.contains("::hglrt::register_constant<") && line.contains(leaf)),
            "`{leaf}` registration in {text}"
        );
    }
}

/// NATIVE-7, FN-6, GEN-7: a call lifted onto a connection gives the description
/// too, and one in a generic function that of each instance's own type.
#[test]
fn a_lifted_and_a_generic_call_give_descriptions() {
    let source = "module demo.shapes\n\
         native const fn named<R>(left: str) -> str\n\
         struct Leg { price: f64 }\n\
         fn labelled(left: str) -> str => named<Leg>(left)\n\
         const fn within<S>(value: S) -> str requires S in struct => named<S>(\"a\")\n\
         test lifted { assert eval labelled(left: [\"a\"]) == [\"b\"] }\n\
         test instance { assert within(Leg(price: 1.0)) == \"b\" }\n";
    let (said, output) = written(source, kept());
    assert_eq!(said, [""; 0]);
    assert!(output.tests.iter().all(|test| test.blocked.is_none()));
    let text: String = output.files.iter().map(|file| file.text.as_str()).collect();
    let calls = text.matches("named_hgl>(::hgl_described_0_, ").count();
    assert!(calls >= 2, "{calls} calls in {text}");
}

/// NATIVE-7: a type with no description is refused at the call, with the path
/// of the field that has it, where the function's own `requires` admits it.
#[test]
fn a_type_with_no_description_is_refused_with_its_path() {
    for (name, subject) in [
        ("Fill", "`Fill.legs[].zone` is a `timezone`, which"),
        ("Book", "`keys(Book.rows)[]` is a `timezone`, which"),
        ("Pair", "`Pair.both[1]` is a `set<i64>`, which"),
        ("timezone", "`timezone`"),
        // TYPE-3: the abstract struct itself has no value.
        ("Event", "`Event`"),
    ] {
        let source = format!(
            "module demo.shapes\n\
             native const fn outline<R>() -> str\n\
             abstract struct Event {{ at: datetime }}\n\
             struct Leg {{\n    price: f64\n    zone: timezone?\n}}\n\
             struct Fill {{ legs: list<Leg> }}\n\
             struct Book {{ rows: dict<timezone, i64> }}\n\
             struct Pair {{ both: tuple<i64, set<i64>> }}\n\
             test one {{ assert outline<{name}>() == \"\" }}\n"
        );
        let (said, output) = written(&source, kept());
        let wanted = format!(
            "the hgraph target does not write the native function `outline` for this type \
             ({subject} has no description for a native function) yet"
        );
        assert_eq!(said, [wanted]);
        assert!(output.tests[0].blocked.is_some());
    }
}

/// NATIVE-7: how many structs stand side by side in a type has no limit.
#[test]
fn a_wide_struct_has_a_description() {
    const FIELDS: usize = 250;
    let each = |write: &dyn Fn(usize) -> String| (0..FIELDS).map(write).collect::<String>();
    let source = format!(
        "module demo.shapes\n\
         native const fn outline<R>() -> str\n\
         {}struct Wide {{\n{}}}\n\
         test one {{ assert outline<Wide>() == \"\" }}\n",
        each(&|at| format!("struct Part{at} {{ held: i64 }}\n")),
        each(&|at| format!("    part{at}: Part{at}\n")),
    );
    let (said, output) = written(&source, kept());
    assert_eq!(said, [""; 0]);
    assert!(output.tests[0].blocked.is_none());
}

/// NATIVE-7, TYPE-6: nor has how many stand one inside another. The type at the
/// end of a long chain is described, or is the one that is refused.
#[test]
fn a_deep_struct_has_a_description() {
    const LINKS: usize = 220;
    for (leaf, refused) in [("i64", false), ("timezone", true)] {
        let mut source = "module demo.shapes\nnative const fn outline<R>() -> str\n".to_string();
        for link in 0..LINKS {
            source.push_str(&format!("struct Link{link} {{ next: Link{} }}\n", link + 1));
        }
        source.push_str(&format!("struct Link{LINKS} {{ end: {leaf} }}\n"));
        source.push_str("test one { assert outline<Link0>() == \"\" }\n");
        let (said, output) = written(&source, kept());
        assert_eq!(output.tests[0].blocked.is_some(), refused, "{said:?}");
        let path = format!(
            "`Link0{}.end` is a `timezone`, which",
            ".next".repeat(LINKS)
        );
        assert_eq!(said.len(), usize::from(refused), "{said:?}");
        assert!(said.iter().all(|said| said.contains(&path)), "{said:?}");
    }
}

/// SVC-30, CSVC-9: the class of an adaptor that offers and takes nothing, as
/// #2001 fixed its shape, beside a value function, whose lines are first.
#[test]
fn a_header_declares_a_native_adaptor() {
    let (found, reported) = provided(&[(
        "file.hgl",
        "module std.file\n\
         export channel file_input() -> result<str?, error>\n\
         export native adaptor file_reader{\n    file_name: str, follow: bool = false,\n} \
         serves file_input\n\
         native const fn size(name: str) -> i64\n",
    )]);
    assert_eq!(reported, [""; 0]);
    let [provider] = found.as_slice() else {
        panic!("one module has a provider: {found:?}");
    };
    assert_eq!(
        provider.text,
        "\
// Written by hgl prepare, format 1: the provider of module std.file for hgraph. Do not edit.
#pragma once

#include <hglrt/connector.h>
#include <hgraph/types/primitive_types.h>
#include <memory>
#include <optional>

namespace hgl_native::std_hgl::file_hgl::n_
{
::hgraph::Int size_hgl(const ::hgraph::Str& name_hgl);

struct file_reader_hgl
{
    struct options
    {
        ::hgraph::Str file_name_hgl;
        ::hgraph::Bool follow_hgl;
    };
    using connector = ::hglrt::connector<::hglrt::result<::std::optional<::hgraph::Str>>>;

    /// The one function the author defines.
    static ::std::unique_ptr<file_reader_hgl> make(const options& given, connector& out);

    virtual ~file_reader_hgl() = default;
    virtual void start() = 0;
    virtual void stop() = 0;
};
}
"
    );
    assert_eq!(marked(provider.text.as_bytes()), Some(1));
    let functions: Vec<_> = provider
        .functions
        .iter()
        .map(|function| {
            let [defined] = function.defined.as_slice() else {
                panic!("each has one function: {function:?}");
            };
            (
                function.kind,
                &*function.name,
                &*defined.name,
                &*defined.symbol,
            )
        })
        .collect();
    assert_eq!(
        functions,
        [
            (
                "adaptor",
                "file_reader",
                "file_reader_hgl::make",
                "_ZN10hgl_native7std_hgl8file_hgl2n_15file_reader_hgl4makeE".trim_end_matches('E'),
            ),
            (
                "function",
                "size",
                "size_hgl",
                "_ZN10hgl_native7std_hgl8file_hgl2n_8size_hgl",
            ),
        ]
    );
}

/// SVC-30 item 5: what a channel sends and gives, each type of the slice. A
/// struct or an enum is declared once, before what names it, and one of
/// another module apart from this one's of the same name. A generic
/// channel's types have the arguments of the `serves` (SVC-35).
#[test]
fn a_header_declares_the_types_an_adaptor_names() {
    let (found, reported) = provided(&[
        (
            "types.hgl",
            "module demo.types\nexport struct Order { day: date }\n",
        ),
        (
            "wire.hgl",
            "module demo.wire\n\
             use demo.types as types\n\
             enum Side { buy = 4, sell = 2 }\n\
             struct Order {\n    side: Side\n    sizes: list<i64>\n    note: str? = null\n}\n\
             channel orders(send: atomic<Order>) -> atomic<Order>\n\
             channel sides(send: Side?) -> Side\n\
             channel others(send: types::Order)\n\
             channel batches<T>(send: list<T>) -> result<T, error>\n\
             native adaptor orders_wire serves orders\n\
             native adaptor sides_wire{after: duration?} serves sides\n\
             native adaptor others_wire serves others\n\
             native adaptor batches_wire serves batches<f64>\n",
        ),
    ]);
    assert_eq!(reported, [""; 0]);
    let [provider] = found.as_slice() else {
        panic!("one module has a provider: {found:?}");
    };
    let class = |name: &str, options: &str, connector: &str, input: &str| {
        format!(
            "\nstruct {name}\n{{\n    struct options\n    {{\n{options}    }};\n    \
             using connector = {connector};\n\n    \
             /// The one function the author defines.\n    \
             static ::std::unique_ptr<{name}> make(const options& given, connector& out);\n\n    \
             virtual ~{name}() = default;\n    virtual void start() = 0;\n    \
             virtual void stop() = 0;\n    \
             virtual void on_input(const {input}& value) = 0;\n}};\n"
        )
    };
    let own = "::hgl_native::demo_hgl::wire_hgl::n_";
    let wanted = [
        "\
// Written by hgl prepare, format 1: the provider of module demo.wire for hgraph. Do not edit.
#pragma once

#include <hglrt/connector.h>
#include <hglrt/values.h>
#include <hgraph/types/primitive_types.h>
#include <hgraph/util/date_time.h>
#include <memory>
#include <optional>

namespace hgl_native::demo_hgl::wire_hgl::n_
{
enum class Side_hgl
{
    buy_hgl,
    sell_hgl,
};

struct Order_hgl
{
    ::hgl_native::demo_hgl::wire_hgl::n_::Side_hgl side_hgl;
    ::hglrt::list<::hgraph::Int> sizes_hgl;
    ::std::optional<::hgraph::Str> note_hgl;
};
"
        .to_string(),
        class(
            "orders_wire_hgl",
            "",
            &format!("::hglrt::connector<{own}::Order_hgl>"),
            &format!("{own}::Order_hgl"),
        ),
        class(
            "sides_wire_hgl",
            "        ::std::optional<::hgraph::TimeDelta> after_hgl;\n",
            &format!("::hglrt::connector<{own}::Side_hgl>"),
            &format!("::std::optional<{own}::Side_hgl>"),
        ),
        "
namespace m_::demo_hgl::types_hgl::t_
{
struct Order_hgl
{
    ::hgraph::Date day_hgl;
};
}
"
        .to_string(),
        class(
            "others_wire_hgl",
            "",
            "::hglrt::link",
            &format!("{own}::m_::demo_hgl::types_hgl::t_::Order_hgl"),
        ),
        class(
            "batches_wire_hgl",
            "",
            "::hglrt::connector<::hglrt::result<::hgraph::Float>>",
            "::hglrt::list<::hgraph::Float>",
        ),
        "}\n".to_string(),
    ];
    assert_eq!(provider.text, wanted.concat());
}

/// SVC-30 item 5, TYPE-16, CSVC-20: the shape of comment 160046 on #2483. A
/// channel that is sent a struct of collections and gives one, whose delta the
/// header declares in it, is of format 2.
#[test]
fn a_header_declares_a_structs_delta() {
    let (found, reported) = provided(&[(
        "socket.hgl",
        "module std.socket\n\
         struct Event {\n    id: i64\n    removed: bool? = null\n}\n\
         struct Command { id: i64 }\n\
         struct Input {\n    commands: list<Command>\n    streams: dict<i64, bytes>\n}\n\
         struct Output {\n    events: atomic<list<Event>>\n    streams: dict<i64, bytes>\n    \
         last: Event\n}\n\
         channel socket(send: atomic<Input>) -> Output\n\
         native adaptor client serves socket\n",
    )]);
    assert_eq!(reported, [""; 0]);
    let [provider] = found.as_slice() else {
        panic!("one module has a provider: {found:?}");
    };
    assert_eq!(
        provider.text,
        "\
// Written by hgl prepare, format 4: the provider of module std.socket for hgraph. Do not edit.
#pragma once

#include <hglrt/bytes.h>
#include <hglrt/collections.h>
#include <hglrt/connector.h>
#include <hglrt/values.h>
#include <hgraph/types/primitive_types.h>
#include <memory>
#include <optional>

namespace hgl_native::std_hgl::socket_hgl::n_
{
struct Event_hgl
{
    ::hgraph::Int id_hgl;
    ::std::optional<::hgraph::Bool> removed_hgl;

    struct delta
    {
        ::std::optional<::hgraph::Int> id_hgl{};
        ::std::optional<::hglrt::nullable_delta<::hgraph::Bool>> removed_hgl{};
        ::hglrt::set<::hgraph::Str> removed{};
    };
};

struct Output_hgl
{
    ::hglrt::list<::hgl_native::std_hgl::socket_hgl::n_::Event_hgl> events_hgl;
    ::hglrt::dict<::hgraph::Int, ::hglrt::bytes> streams_hgl;
    ::hgl_native::std_hgl::socket_hgl::n_::Event_hgl last_hgl;

    struct delta
    {
        ::std::optional<::hglrt::list<::hgl_native::std_hgl::socket_hgl::n_::Event_hgl>> events_hgl{};
        ::std::optional<::hglrt::dict_delta<::hgraph::Int, ::hglrt::bytes>> streams_hgl{};
        ::std::optional<::hgl_native::std_hgl::socket_hgl::n_::Event_hgl::delta> last_hgl{};
        ::hglrt::set<::hgraph::Str> removed{};
    };
};

struct Command_hgl
{
    ::hgraph::Int id_hgl;
};

struct Input_hgl
{
    ::hglrt::list<::hgl_native::std_hgl::socket_hgl::n_::Command_hgl> commands_hgl;
    ::hglrt::dict<::hgraph::Int, ::hglrt::bytes> streams_hgl;
};

struct client_hgl
{
    struct options
    {
    };
    using connector = ::hglrt::connector<::hgl_native::std_hgl::socket_hgl::n_::Output_hgl::delta>;

    /// The one function the author defines.
    static ::std::unique_ptr<client_hgl> make(const options& given, connector& out);

    virtual ~client_hgl() = default;
    virtual void start() = 0;
    virtual void stop() = 0;
    virtual void on_input(const ::hgl_native::std_hgl::socket_hgl::n_::Input_hgl& value) = 0;
};
}
"
    );
    assert_eq!(marked(provider.text.as_bytes()), Some(4));
}

/// The table of section 1 of the same comment: `delta<R>` for each form of R.
/// The delta of a member is written wherever the library would take another.
#[test]
fn a_connector_takes_the_delta_of_each_result() {
    let own = "::hgl_native::m_hgl::n_";
    for (result, wanted) in [
        ("i64?", "nullable_delta<::hgraph::Int>".to_string()),
        ("Side?", format!("nullable_delta<{own}::Side_hgl>")),
        ("atomic<str?>", "nullable_delta<::hgraph::Str>".into()),
        ("atomic<Row?>", format!("nullable_delta<{own}::Row_hgl>")),
        (
            "Row?",
            format!("nullable_delta<{own}::Row_hgl, {own}::Row_hgl::delta>"),
        ),
        (
            "atomic<list<i64>?>",
            "nullable_delta<::hglrt::list<::hgraph::Int>, ::hglrt::list<::hgraph::Int>>".into(),
        ),
        ("set<Side>", format!("set_delta<{own}::Side_hgl>")),
        (
            "dict<str, i64>",
            "dict_delta<::hgraph::Str, ::hgraph::Int>".into(),
        ),
        (
            "dict<i64, Row>",
            format!("dict_delta<::hgraph::Int, {own}::Row_hgl, {own}::Row_hgl::delta>"),
        ),
        (
            "dict<i64, atomic<Row>>",
            format!("dict_delta<::hgraph::Int, {own}::Row_hgl>"),
        ),
        (
            "dict<i64, atomic<set<str>>>",
            "dict_delta<::hgraph::Int, ::hglrt::set<::hgraph::Str>, ::hglrt::set<::hgraph::Str>>"
                .into(),
        ),
        (
            "dict<i64, i64?>",
            "dict_delta<::hgraph::Int, ::std::optional<::hgraph::Int>, \
             ::hglrt::nullable_delta<::hgraph::Int>>"
                .into(),
        ),
        (
            "dict<i64, result<list<i64>, error>>",
            "dict_delta<::hgraph::Int, ::hglrt::result<::hglrt::list<::hgraph::Int>>>".into(),
        ),
        (
            "list<i64>",
            "list_delta<::hglrt::list<::hgraph::Int>>".into(),
        ),
        (
            "list<Row, 2>",
            format!("list_delta<::std::array<{own}::Row_hgl, 2>, {own}::Row_hgl::delta>"),
        ),
        (
            "list<set<str>>",
            "list_delta<::hglrt::list<::hglrt::set<::hgraph::Str>>, \
             ::hglrt::set_delta<::hgraph::Str>>"
                .into(),
        ),
        ("Row", format!("{own}::Row_hgl::delta")),
    ] {
        let wanted = if result == "Row" {
            wanted
        } else {
            format!("::hglrt::{wanted}")
        };
        let source = format!(
            "module m\nenum Side {{ buy, sell }}\nstruct Row {{ side: Side }}\n\
             channel wire() -> {result}\nnative adaptor socket serves wire\n"
        );
        let (found, reported) = provided(&[("m.hgl", &source)]);
        assert_eq!(reported, [""; 0], "{result}");
        let text = &found[0].text;
        let connector = format!("    using connector = ::hglrt::connector<{wanted}>;\n");
        assert!(text.contains(&connector), "{result}: {connector}{text}");
        assert!(text.contains("#include <hglrt/collections.h>\n"), "{text}");
        assert_eq!(marked(text.as_bytes()), Some(2), "{result}");
        // An atomic is published whole, and needs no delta of its struct.
        let delta = text.contains("    struct delta\n");
        assert_eq!(delta, wanted.contains("::delta"), "{result}: {text}");
    }
}

/// A parameter is given whole, at any depth, each `atomic` as its value.
#[test]
fn a_parameter_holds_types_at_any_depth() {
    let own = "::hgl_native::m_hgl::n_";
    for (sent, wanted) in [
        (
            "tuple<i64, Row?>",
            format!("::std::tuple<::hgraph::Int, ::std::optional<{own}::Row_hgl>>"),
        ),
        (
            "dict<Side, atomic<list<Row, 2>>>",
            format!("::hglrt::dict<{own}::Side_hgl, ::std::array<{own}::Row_hgl, 2>>"),
        ),
        (
            "list<set<date>>",
            "::hglrt::list<::hglrt::set<::hgraph::Date>>".to_string(),
        ),
        (
            "atomic<result<Row, error>?>",
            format!("::std::optional<::hglrt::result<{own}::Row_hgl>>"),
        ),
    ] {
        let source = format!(
            "module m\nenum Side {{ buy, sell }}\nstruct Inner {{ side: Side }}\n\
             struct Row {{ inner: Inner }}\n\
             channel wire(send: {sent})\nnative adaptor socket serves wire\n"
        );
        let (found, reported) = provided(&[("m.hgl", &source)]);
        assert_eq!(reported, [""; 0], "{sent}");
        let text = &found[0].text;
        let entry = format!("    virtual void on_input(const {wanted}& value) = 0;\n");
        assert!(text.contains(&entry), "{sent}: {entry}{text}");
        assert_eq!(marked(text.as_bytes()), Some(2), "{sent}");
    }
}

/// CSVC-6, CSVC-23: the id of a client and of a request are the library's own
/// types on both sides, wherever a scalar is, in the parameter and in the
/// result. Their header is of format 3, and nothing converts them (#2832).
#[test]
fn a_channel_carries_a_requests_key() {
    let key = "::std::tuple<::hglrt::requestor_id, ::hglrt::request_id>";
    let source = "module m\n\
         struct Asked {\n    key: tuple<requestor_id, request_id>\n    to: i64\n}\n\
         struct Told {\n    client: requestor_id\n    last: request_id?\n}\n\
         channel ask(send: atomic<list<Asked>>) -> Told\n\
         channel end(send: tuple<requestor_id, request_id>) -> requestor_id\n\
         native adaptor asker serves ask\n\
         native adaptor ender serves end\n";
    let (found, reported) = provided(&[("m.hgl", source)]);
    assert_eq!(reported, [""; 0]);
    let text = &found[0].text;
    for part in [
        "#include <hglrt/service_ids.h>\n".to_string(),
        "#include <tuple>\n".to_string(),
        format!("struct Asked_hgl\n{{\n    {key} key_hgl;\n    ::hgraph::Int to_hgl;\n}};\n"),
        "        ::std::optional<::hglrt::requestor_id> client_hgl{};\n        \
         ::std::optional<::hglrt::nullable_delta<::hglrt::request_id>> last_hgl{};\n"
            .to_string(),
        format!("    virtual void on_input(const {key}& value) = 0;\n"),
        "    using connector = ::hglrt::connector<::hglrt::requestor_id>;\n".to_string(),
    ] {
        assert!(text.contains(&part), "{part}{text}");
    }
    assert_eq!(marked(text.as_bytes()), Some(3));

    // Neither is the key of a dictionary or of a set there.
    let source = "module m\n\
         channel a(send: dict<requestor_id, i64>)\n\
         channel b(send: set<request_id>)\n\
         native adaptor on_a serves a\n\
         native adaptor on_b serves b\n";
    let (found, reported) = provided(&[("m.hgl", source)]);
    assert!(found.is_empty(), "{found:?}");
    let said: Vec<_> = reported
        .iter()
        .map(|report| report.split_once("native adaptor ").expect(report).1)
        .collect();
    assert_eq!(
        said,
        [
            "`on_a` (a value of `dict<requestor_id, i64>`, whose key is `requestor_id`) yet",
            "`on_b` (a value of `set<request_id>`, whose key is `request_id`) yet",
        ]
    );
}

/// A module's struct is declared once, with its delta where one adaptor offers
/// it, though another is only given it whole. Without that one the header is
/// of format 1.
#[test]
fn a_struct_is_declared_once_for_two_adaptors() {
    let text = |result: &str| {
        let source = format!(
            "module m\nstruct Row {{ size: i64 }}\n\
             channel first(send: Row)\nchannel second() -> {result}\n\
             native adaptor one serves first\nnative adaptor two serves second\n"
        );
        let (found, reported) = provided(&[("m.hgl", &source)]);
        assert_eq!(reported, [""; 0]);
        assert_eq!(found[0].text.matches("struct Row_hgl\n").count(), 1);
        found[0].text.clone()
    };
    let changed = text("dict<i64, Row>");
    assert!(changed.contains(
        "struct Row_hgl\n{\n    ::hgraph::Int size_hgl;\n\n    struct delta\n    {\n        \
         ::std::optional<::hgraph::Int> size_hgl{};\n        \
         ::hglrt::set<::hgraph::Str> removed{};\n    };\n};\n"
    ));
    let whole = text("atomic<Row>");
    assert_eq!(marked(whole.as_bytes()), Some(1));
    assert!(whole.contains("struct Row_hgl\n{\n    ::hgraph::Int size_hgl;\n};\n"));
    assert!(!whole.contains("collections.h"), "{whole}");
}

/// CSVC-9.1, CSVC-20.7, SVC-41, TYPE-16a: a delta crosses whole in
/// either direction. A window inside its argument publishes one sample.
#[test]
fn a_delta_value_crosses_once() {
    let (found, reported) = provided(&[
        (
            "m.hgl",
            "module m\n\
             channel wire(send: delta<set<i64>>) -> delta<set<i64>>\n\
             channel samples(send: delta<dict<i64, rolling_window<i64, 2>>>)\n\
             native adaptor link serves wire\n\
             native adaptor sink serves samples\n",
        ),
        (
            "part.hgl",
            "module m part provider\n\
             native adaptor link serves wire { start; when; stop; }\n\
             native adaptor sink serves samples { start; when; stop; }\n",
        ),
    ]);
    assert_eq!(reported, [""; 0]);
    let header = &found[0].text;
    assert_eq!(marked(header.as_bytes()), Some(6));
    let set = "::hglrt::set_delta<::hgraph::Int>";
    let dict = "::hglrt::dict_delta<::hgraph::Int, ::hglrt::list<::hgraph::Int>, ::hgraph::Int>";
    assert!(
        header.contains(&format!("using connector = ::hglrt::connector<{set}>;")),
        "{header}"
    );
    for ty in [set, dict] {
        assert!(
            header.contains(&format!("void on_input(const {ty}& value)")),
            "{header}"
        );
    }
}

/// SVC-35: a type pack takes every type argument that is left, as it does where
/// a run binds the adaptor.
#[test]
fn a_type_pack_gives_a_tuple_of_all_it_takes() {
    let (found, reported) = provided(&[(
        "m.hgl",
        "module m\nchannel batch<T, ...Ts>(send: tuple<T, ...Ts>)\n\
         native adaptor sink serves batch<bool, i64, str>\n",
    )]);
    assert_eq!(reported, [""; 0]);
    let wanted = "virtual void on_input(const \
                  ::std::tuple<::hgraph::Bool, ::hgraph::Int, ::hgraph::Str>& value) = 0;";
    assert!(found[0].text.contains(wanted), "{}", found[0].text);
}

/// SVC-30 item 5, SVC-35 item 3: a native adaptor of a channel that selects its
/// parameter or result type from a type pack (`Ts[i]`) gets its connector and
/// `on_input`, and a run that binds it builds (#2796).
#[test]
fn a_channel_that_selects_from_a_type_pack_gets_its_connector() {
    // Exact scalar case: stays format 1, and binds without being called.
    let scalar = [
        (
            "m.hgl",
            "module m\n\
             channel pick<const i: i64, ...Ts>() -> Ts[i]\n\
             native adaptor source serves pick<0, i64>\n\
             export feed heard() -> i64\n\
             adaptor still serves heard { heard = 1 }\n\
             integration_test binds {\n\
                 bind source\n\
                 bind still\n\
                 let seen = run{length: 1ms} listened()\n\
             }\n\
             fn listened() -> i64 => heard()\n",
        ),
        (
            "provider.hgl",
            "module m part provider\n\
             native adaptor source serves pick<0, i64> { start; stop; }\n",
        ),
    ];
    let (_, _, diagnostics) = analysed(&scalar);
    assert!(!diagnostics.has_errors(), "{diagnostics:?}");
    let (found, reported) = provided(&scalar);
    assert_eq!(reported, [""; 0]);
    assert_eq!(found.len(), 1);
    assert!(
        found[0].text.contains("struct source_hgl\n")
            && found[0]
                .text
                .contains("using connector = ::hglrt::connector<::hgraph::Int>;"),
        "{}",
        found[0].text
    );
    assert_eq!(marked(found[0].text.as_bytes()), Some(1));
    let (told, output) = with_providers(&scalar, &|_| Ok("/lib".to_string()));
    assert_eq!(told, [""; 0]);
    let emitted: String = output.files.iter().map(|file| &*file.text).collect();
    assert!(
        emitted.contains(
            "::hglrt::channels::serve<::hgl_native::m_hgl::n_::source_hgl, \
             ::hgraph::TS<::hgraph::Int>, void>"
        ),
        "{emitted}"
    );

    // Parameter and result selection, constant and computed indices, and a
    // structured type selected from a pack.
    let files = [
        (
            "m.hgl",
            "module m\n\
             const IDX: i64 = 1\n\
             struct Row { x: i64 }\n\
             channel pick<const i: i64, ...Ts>() -> Ts[i]\n\
             channel echo<const i: i64, ...Ts>(send: Ts[i]) -> Ts[i]\n\
             native adaptor source serves pick<0, i64>\n\
             native adaptor computed serves pick<1 - 1, str, i64>\n\
             native adaptor relay serves echo<IDX, str, i64>\n\
             native adaptor rows serves echo<1, str, Row>\n\
             export feed heard() -> i64\n\
             adaptor forwarding serves heard {\n\
                 heard = pick<0, i64>() + echo<IDX, str, i64>(1)\n\
             }\n\
             integration_test binds {\n\
                 bind source\n\
                 bind computed\n\
                 bind relay\n\
                 bind rows\n\
                 bind forwarding\n\
                 let seen = run{length: 1ms} listened()\n\
             }\n\
             fn listened() -> i64 => heard()\n",
        ),
        (
            "provider.hgl",
            "module m part provider\n\
             native adaptor source serves pick<0, i64> { start; stop; }\n\
             native adaptor computed serves pick<0, str, i64> { start; stop; }\n\
             native adaptor relay serves echo<IDX, str, i64> { start; when; stop; }\n\
             native adaptor rows serves echo<1, str, Row> { start; when; stop; }\n",
        ),
    ];
    let (_, _, diagnostics) = analysed(&files);
    assert!(!diagnostics.has_errors(), "{diagnostics:?}");

    let (found, reported) = provided(&files);
    assert_eq!(reported, [""; 0]);
    assert_eq!(found.len(), 1);
    let text = &found[0].text;
    for wanted in [
        "struct source_hgl\n",
        "struct computed_hgl\n",
        "struct relay_hgl\n",
        "struct rows_hgl\n",
        "using connector = ::hglrt::connector<::hgraph::Int>;",
        "using connector = ::hglrt::connector<::hgraph::Str>;",
        "using connector = ::hglrt::connector<::hgl_native::m_hgl::n_::Row_hgl::delta>;",
        "virtual void on_input(const ::hgraph::Int& value) = 0;",
        "virtual void on_input(const ::hgl_native::m_hgl::n_::Row_hgl& value) = 0;",
    ] {
        assert!(text.contains(wanted), "missing {wanted} in:\n{text}");
    }
    assert_eq!(marked(text.as_bytes()), Some(2));

    let (told, output) = with_providers(&files, &|_| Ok("/lib".to_string()));
    assert_eq!(told, [""; 0]);
    let emitted: String = output.files.iter().map(|file| &*file.text).collect();
    for wanted in [
        "::hglrt::channels::serve<::hgl_native::m_hgl::n_::source_hgl, \
         ::hgraph::TS<::hgraph::Int>, void>",
        "::hglrt::channels::serve<::hgl_native::m_hgl::n_::computed_hgl, \
         ::hgraph::TS<::hgraph::Str>, void>",
        "::hglrt::channels::serve<::hgl_native::m_hgl::n_::relay_hgl, \
         ::hgraph::TS<::hgraph::Int>, ::hgraph::TS<::hgraph::Int>>",
        "::hglrt::channels::serve<::hgl_native::m_hgl::n_::rows_hgl, ",
    ] {
        assert!(emitted.contains(wanted), "missing {wanted} in:\n{emitted}");
    }
}

/// The structs `S0` to `S30`, each with two fields of the one before.
/// Read at each place it is named, `S30` would be read 2^30 times.
fn shared_structs() -> String {
    (1..=30).fold("struct S0 { x: i64 }\n".to_string(), |all, at| {
        let of = at - 1;
        format!("{all}struct S{at} {{\n    a: S{of}\n    b: S{of}\n}}\n")
    })
}

/// A struct that several fields share is read, declared and converted once, in
/// each direction and for its delta, however deep it stands.
#[test]
fn a_shared_struct_is_written_once() {
    let module = |result: &str| {
        format!(
            "module m\n{}channel rows(send: atomic<S30>) -> {result}\n\
         native adaptor socket serves rows\n\
         export feed heard() -> i64\n\
         adaptor still serves heard {{ heard = 1 }}\n\
         integration_test binds {{\n    bind socket\n    bind still\n    \
         let seen = run{{length: 1ms}} heard_once()\n}}\n\
         fn heard_once() -> i64 => heard()\n",
            shared_structs()
        )
    };
    let (found, reported) = provided(&[("m.hgl", &module("S30"))]);
    assert_eq!(reported, [""; 0]);
    assert_eq!(found[0].text.matches("\nstruct S").count(), 31);
    // The schema of a temporal struct is not shared so, and a deep one is slow.
    let source = module("S5");
    let files = [("m.hgl", source.as_str())];
    let (told, output) = with_providers(&files, &|_| Ok("/lib".to_string()));
    assert_eq!(told, [""; 0]);
    let text: String = output.files.iter().map(|file| &*file.text).collect();
    // Of S0 to S30 as they are sent, and of the deltas of S0 to S5.
    assert_eq!(text.matches("static constexpr auto crossing_").count(), 37);
}

/// An adaptor outside the slice is reported by name, with the type that
/// keeps it out, and nothing of it is written, its types and headers among
/// it. An implementation part adds nothing (SVC-30 item 4).
#[test]
fn an_adaptor_not_written_yet_is_reported_and_left_out() {
    let (found, reported) = provided(&[
        (
            "wire.hgl",
            "module wire\n\
             enum Mode { on, off }\n\
             struct Pair<T> { a: T }\n\
             abstract struct Shape { mode: Mode }\n\
             struct Zoned {\n    mode: Mode\n    zone: timezone\n}\n\
             struct Holds { all: list<Zoned> }\n\
             struct Chain { next: Chain? }\n\
             struct Placed { at: tuple<i64, i64> }\n\
             struct Point { x: i64 }\n\
             channel a(send: Pair<i64>)\n\
             channel b(send: atomic<Shape>)\n\
             channel c(send: Holds)\n\
             channel d(send: atomic<Chain>)\n\
             channel e() -> tuple<i64, str>\n\
             channel f() -> Placed\n\
             channel g<T>() -> T\n\
             channel h(send: dict<Point, i64>)\n\
             channel i(send: timezone)\n\
             channel j(send: Mode)\n\
             channel k() -> dict<i64, tuple<i64, i64>>\n\
             native adaptor on_a serves a\n\
             native adaptor on_b serves b\n\
             native adaptor on_c serves c\n\
             native adaptor on_d serves d\n\
             native adaptor on_e serves e\n\
             native adaptor on_f serves f\n\
             native adaptor on_g<T> serves g<T>\n\
             native adaptor on_h serves h\n\
             native adaptor on_i serves i\n\
             native adaptor on_j{mode: Mode} serves j\n\
             native adaptor on_k serves k\n\
             native adaptor good serves g<i64>\n",
        ),
        (
            "part.hgl",
            "module wire part provider\nnative adaptor good serves g<i64> { start; stop; }\n",
        ),
    ]);
    let said: Vec<_> = reported
        .iter()
        .map(|report| report.split_once("native adaptor ").expect(report).1)
        .collect();
    assert_eq!(
        said,
        [
            "`on_a` (a value of `Pair<i64>`, which is generic) yet",
            "`on_b` (a value of `Shape`, which is abstract) yet",
            "`on_c` (a value of `Zoned`, whose `zone` is `timezone`) yet",
            "`on_d` (a value of `Chain`, which holds itself) yet",
            "`on_e` (the delta of `tuple<i64, str>`) yet",
            "`on_f` (the delta of `Placed`, whose `at` is `tuple<i64, i64>`) yet",
            "`on_g` (generic) yet",
            "`on_h` (a value of `dict<Point, i64>`, whose key is `Point`) yet",
            "`on_i` (a value of `timezone`) yet",
            "`on_j` (a value of `Mode`) yet",
            "`on_k` (the delta of `tuple<i64, i64>`) yet",
        ]
    );
    assert!(reported[0].starts_with("wire.hgl:24:16 "), "{reported:?}");
    let [provider] = found.as_slice() else {
        panic!("one module has a provider: {found:?}");
    };
    let [function] = provider.functions.as_slice() else {
        panic!("one adaptor is written: {provider:?}");
    };
    assert_eq!(function.declared.len(), 1);
    // What is left out makes no header one of a later format.
    assert_eq!(marked(provider.text.as_bytes()), Some(1));
    let start = "\
#include <hglrt/connector.h>
#include <hgraph/types/primitive_types.h>
#include <memory>

namespace hgl_native::wire_hgl::n_
{
struct good_hgl
";
    assert!(provider.text.contains(start), "{}", provider.text);
}

/// NATIVE-7: a committed header of format 1 is held to that format, and an
/// adaptor it leaves out is reported where a run binds it. So is one of a
/// module that format 1 has no header for, where there is none.
#[test]
fn a_header_of_format_1_leaves_a_later_adaptor_out() {
    let mixed = "module demo.wire\n\
         native const fn one() -> i64\n\
         channel wire() -> dict<i64, str>\n\
         native adaptor socket serves wire\n\
         export feed heard() -> i64\n\
         adaptor still serves heard { heard = 1 }\n\
         integration_test binds {\n    bind socket\n    bind still\n    \
         let seen = run{length: 1ms} listened()\n}\n\
         fn listened() -> i64 => heard()\n";
    let alone = mixed.replace("native const fn one() -> i64\n", "");
    let run = |source: &str, committed: Committed| {
        let (_, program, mut diagnostics) = analysed(&[("m.hgl", source)]);
        assert!(!diagnostics.has_errors(), "{diagnostics:?}");
        let lowered = hgl_lower::lower(
            &program,
            hgl_hgraph::CALLABLE_LIMITS,
            hgl_hgraph::RETURNING_PASSES,
            &mut diagnostics,
        );
        let files = ProviderFiles {
            root: &|_| Ok("/lib".to_string()),
            header: &|path| {
                assert_eq!(path, "/lib/demo/wire.hpp");
                committed
            },
        };
        let name = |_| "m.hgl".to_string();
        let output = hgl_hgraph::transpile(&lowered, &name, files, &mut diagnostics);
        let formats: Vec<_> = output
            .providers
            .iter()
            .map(|native| marked(native.provider.text.as_bytes()).unwrap())
            .collect();
        let said: Vec<_> = diagnostics
            .as_slice()
            .iter()
            .map(|diagnostic| diagnostic.message.clone())
            .collect();
        (formats, said.join("\n"))
    };
    let left_out = |why: &str| {
        format!(
            "the hgraph target does not write a provider of the native adaptor `socket` ({why}) yet"
        )
    };
    let written_again =
        left_out("its header has format 1, which leaves it out: `hgl prepare` writes it again");
    assert_eq!(
        run(mixed, Committed::Format(1)),
        (vec![1], written_again.clone())
    );
    assert_eq!(run(&alone, Committed::Format(1)), (vec![], written_again));
    assert_eq!(
        run(&alone, Committed::Missing),
        (
            vec![],
            left_out("it has no header: `hgl prepare` writes one")
        )
    );
    // CSVC-20.7, NATIVE-7: format 5 omitted a delta-valued channel.
    let delta = mixed.replace("dict<i64, str>", "delta<set<i64>>");
    assert_eq!(
        run(&delta, Committed::Format(5)),
        (
            vec![1],
            left_out("its header has format 5, which leaves it out: `hgl prepare` writes it again")
        )
    );
    assert_eq!(run(&delta, Committed::Format(6)), (vec![6], String::new()));
    // Each of the rest is held to all the module declares.
    for (source, committed) in [
        (mixed, Committed::Missing),
        (mixed, Committed::Other),
        (mixed, Committed::Format(2)),
        (mixed, Committed::Format(3)),
        (&alone, Committed::Other),
    ] {
        assert_eq!(run(source, committed), (vec![2], String::new()));
    }
}

/// SVC-16, CSVC-11, CSVC-20: a call of a channel whose result has a delta of its
/// own is written in each form, and the instance is served with that result's
/// form, by which the queue joins its deltas.
#[test]
fn a_call_that_receives_deltas_is_written() {
    let source = |result: &str, call: &str| {
        format!(
            "module demo.wire\n\
             enum Level {{ low = 3, high = 1 }}\n\
             struct Piece {{\n    id: i64\n    level: Level\n}}\n\
             channel wire() -> {result}\n\
             native adaptor socket serves wire\n\
             export feed heard() -> bool\n\
             fn told<T>(value: T) -> bool {{ when {{ return true }} }}\n\
             adaptor ear serves heard {{ heard = told({call}) }}\n\
             integration_test binds {{\n    bind ear\n    bind socket\n    \
             let seen = run{{length: 1ms}} listened()\n}}\n\
             fn listened() -> bool => heard()\n"
        )
    };
    for result in [
        "dict<i64, str>",
        "dict<i64, Piece>",
        "set<Level>",
        "list<Level>",
        "Piece",
        "Level?",
        "atomic<Piece?>",
    ] {
        for (call, form) in [
            ("wire()", "plain"),
            ("burst(wire())", "burst"),
            ("conflate(wire())", "conflate"),
        ] {
            let (_, program, mut diagnostics) = analysed(&[("m.hgl", &source(result, call))]);
            assert!(!diagnostics.has_errors(), "{result}: {diagnostics:?}");
            let lowered = hgl_lower::lower(
                &program,
                hgl_hgraph::CALLABLE_LIMITS,
                hgl_hgraph::RETURNING_PASSES,
                &mut diagnostics,
            );
            let name = |_| "m.hgl".to_string();
            let output = hgl_hgraph::transpile(&lowered, &name, kept(), &mut diagnostics);
            assert!(
                diagnostics.as_slice().is_empty(),
                "{call} of {result}: {diagnostics:?}"
            );
            let text: String = output.files.iter().map(|file| file.text.as_str()).collect();
            // What the call and the instance say of the result is one form.
            let called = format!("::hglrt::channels::Call<::hglrt::channels::Form::{form}, ");
            let (_, called) = text.split_once(&called).expect("the call is written");
            let (types, _) = called
                .split_once(", void, false, false>{")
                .expect("its types");
            let served = format!("::socket_hgl, {types}, void>(");
            assert!(text.contains(&served), "{served:?} in {text}");
        }
    }
}

/// NATIVE-7, SVC-30: the check of a provider asks its object for an adaptor's
/// `make`, though no call names it, and the module's provider is there
/// for each executable that links the module.
#[test]
fn a_build_asks_for_an_adaptors_make() {
    let (_, program, mut diagnostics) = analysed(&[(
        "wire.hgl",
        "module demo.wire\n\
         channel ticks() -> i64\n\
         native adaptor socket serves ticks\n\
         test nothing { assert true }\n",
    )]);
    let lowered = hgl_lower::lower(
        &program,
        hgl_hgraph::CALLABLE_LIMITS,
        hgl_hgraph::RETURNING_PASSES,
        &mut diagnostics,
    );
    let name = |_| "m.hgl".to_string();
    let output = hgl_hgraph::transpile(&lowered, &name, kept(), &mut diagnostics);
    assert!(diagnostics.as_slice().is_empty(), "{diagnostics:?}");
    let [native] = output.providers.as_slice() else {
        panic!("one module has a provider: {:?}", output.providers);
    };
    let check = output.files.iter().find(|file| file.path == native.check);
    let check = &check.expect("the check is written").text;
    let make = "= &::hgl_native::demo_hgl::wire_hgl::n_::socket_hgl::make;\n";
    assert!(check.contains(make), "{check}");
    // Its text changes with the class, and so its object is made again.
    assert!(
        check.contains("//       virtual void start() = 0;\n"),
        "{check}"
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
    let (sources, program, mut diagnostics) = analysed(&[
        (
            "words.hgl",
            "module demo.words\n\
             export native const fn trim(value: str, by: i64 = 1) -> str\n\
             const fn unused() -> bool => false\n\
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
    let lowered = hgl_lower::lower(
        &program,
        hgl_hgraph::CALLABLE_LIMITS,
        hgl_hgraph::RETURNING_PASSES,
        &mut diagnostics,
    );
    let files = ProviderFiles {
        root: &|_| Ok("/lib/native/hgraph".to_string()),
        ..kept()
    };
    // NATIVE-7: a direct provider call has no generated HGL wrapper.
    // The provider and its check must survive without a library unit.
    let output = hgl_hgraph::transpile_project(
        &lowered,
        &|_, line| Some(("m.hgl".to_string(), line)),
        files,
        hgl_hgraph::Entries::All,
        false,
        &|at| sources.file(at.file).name() == "words.hgl",
        &mut diagnostics,
    );
    assert!(output.units.iter().all(|unit| unit.module != "demo.words"));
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
        function.defined[0].symbol,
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
        function.defined[0].prototype
    );
    assert!(unit.contains(&included), "{unit}");
    assert!(output.files.iter().all(|file| !file.path.contains("prov-")));
    // FN-3: wiring that repeats a statement calls it once.
    let function = "::hgl_native::demo_hgl::words_hgl::n_::trim_hgl";
    let call = format!("::hglrt::provided<&{function}>(");
    assert!(unit.matches(&call).count() >= 2, "{unit}");
    assert!(file(&native.check).contains(&included));
    assert!(file(&native.check).contains(&format!("= &{function};\n")));
    let linked: Vec<_> = output
        .executables
        .iter()
        .map(|executable| (executable.module.as_str(), executable.providers.as_slice()))
        .collect();
    assert_eq!(linked, [("demo.alone", &[][..]), ("demo.app", &[0])]);

    // RUN-1, NATIVE-7: debug links include even unrelated providers
    // without pulling in other test modules.
    let debug = hgl_hgraph::transpile_project(
        &lowered,
        &|_, line| Some(("m.hgl".to_string(), line)),
        files,
        hgl_hgraph::Entries::All,
        true,
        &|at| sources.file(at.file).name() == "words.hgl",
        &mut diagnostics,
    );
    assert_eq!(debug.executables.len(), 2);
    for (entry, ordinary) in debug.executables.iter().zip(&output.executables) {
        assert_eq!(entry.providers, [0]);
        assert_eq!(entry.units, ordinary.units);
    }
}

/// NATIVE-7, LIB-12: a call of a native with no provider is not written,
/// and says why. Its declaration alone is no reason to report.
#[test]
fn a_call_with_no_provider_says_why() {
    let source = "module demo.words\n\
         native const fn trim(value: str) -> str\n\
         native const fn flags(value: set<i64>) -> i64\n\
         test calls { assert trim(\"a\") == \"a\" }\n\
         test other { assert flags({1,}) == 1 }\n";
    for (given, wanted) in [
        (
            true,
            "`trim` (a source root given has no hgl.toml to keep its provider beside) yet",
        ),
        (false, "`flags` (a value of `set<i64>`) yet"),
    ] {
        let (_, program, mut diagnostics) = analysed(&[("m.hgl", source)]);
        let lowered = hgl_lower::lower(
            &program,
            hgl_hgraph::CALLABLE_LIMITS,
            hgl_hgraph::RETURNING_PASSES,
            &mut diagnostics,
        );
        let root = |at| {
            if given {
                no_provider(at)
            } else {
                Ok("/lib".to_string())
            }
        };
        let name = |_| "m.hgl".to_string();
        let files = ProviderFiles {
            root: &root,
            ..kept()
        };
        let output = hgl_hgraph::transpile(&lowered, &name, files, &mut diagnostics);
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

/// Analyses, lowers and writes `source` with `files`, and gives what was
/// reported with the output.
fn written(source: &str, files: ProviderFiles) -> (Vec<String>, hgl_hgraph::Output) {
    let (_, program, mut diagnostics) = analysed(&[("m.hgl", source)]);
    assert!(!diagnostics.has_errors(), "{diagnostics:?}");
    let lowered = hgl_lower::lower(
        &program,
        hgl_hgraph::CALLABLE_LIMITS,
        hgl_hgraph::RETURNING_PASSES,
        &mut diagnostics,
    );
    let name = |_| "m.hgl".to_string();
    let output = hgl_hgraph::transpile(&lowered, &name, files, &mut diagnostics);
    let said = diagnostics.as_slice().iter();
    (said.map(|one| one.message.clone()).collect(), output)
}

/// NATIVE-6, NATIVE-7: a native type is a pointer to data of the author's,
/// with a function for each property and for what the target needs of a value.
/// The structs and the types come before the functions that name them, and a
/// struct that an adaptor names too is declared once, with its delta.
#[test]
fn a_header_declares_a_native_type() {
    let (found, reported) = provided(&[(
        "wires.hgl",
        "module demo.wires\n\
         native const fn wire(number: i64, peer: Address) -> Wire\n\
         native const fn number_of(one: Wire) -> i64\n\
         struct Address { host: str }\n\
         export native type Wire {\n    peer: Address\n    size: i64?\n}\n\
         channel heard() -> Address\n\
         native adaptor socket serves heard\n",
    )]);
    assert_eq!(reported, [""; 0]);
    let [provider] = found.as_slice() else {
        panic!("one module has a provider: {found:?}");
    };
    assert_eq!(
        provider.text,
        "\
// Written by hgl prepare, format 3: the provider of module demo.wires for hgraph. Do not edit.
#pragma once

#include <cstddef>
#include <hglrt/collections.h>
#include <hglrt/connector.h>
#include <hgraph/types/primitive_types.h>
#include <memory>
#include <optional>

namespace hgl_native::demo_hgl::wires_hgl::n_
{
struct Address_hgl
{
    ::hgraph::Str host_hgl;

    struct delta
    {
        ::std::optional<::hgraph::Str> host_hgl{};
        ::hglrt::set<::hgraph::Str> removed{};
    };
};

struct Wire_hgl
{
    /// What a value holds. The author defines it, and the functions below.
    struct data;

    static bool same(const data& lhs, const data& rhs);
    static ::std::size_t hash(const data& value);
    static ::hgraph::Str text(const data& value);
    static ::hgl_native::demo_hgl::wires_hgl::n_::Address_hgl peer_hgl(const data& value);
    static ::std::optional<::hgraph::Int> size_hgl(const data& value);

    ::std::shared_ptr<const data> held;

    friend bool operator==(const Wire_hgl& lhs, const Wire_hgl& rhs)
    {
        return lhs.held == rhs.held || (lhs.held && rhs.held && same(*lhs.held, *rhs.held));
    }
};

::hgl_native::demo_hgl::wires_hgl::n_::Wire_hgl wire_hgl(::hgraph::Int number_hgl, const ::hgl_native::demo_hgl::wires_hgl::n_::Address_hgl& peer_hgl);
::hgraph::Int number_of_hgl(const ::hgl_native::demo_hgl::wires_hgl::n_::Wire_hgl& one_hgl);

struct socket_hgl
{
    struct options
    {
    };
    using connector = ::hglrt::connector<::hgl_native::demo_hgl::wires_hgl::n_::Address_hgl::delta>;

    /// The one function the author defines.
    static ::std::unique_ptr<socket_hgl> make(const options& given, connector& out);

    virtual ~socket_hgl() = default;
    virtual void start() = 0;
    virtual void stop() = 0;
};
}
"
    );
    let defined: Vec<_> = provider.functions[2]
        .defined
        .iter()
        .map(|defined| (defined.part.as_deref(), &*defined.name))
        .collect();
    assert_eq!(
        defined,
        [
            (Some("same"), "Wire_hgl::same"),
            (Some("hash"), "Wire_hgl::hash"),
            (Some("text"), "Wire_hgl::text"),
            (Some("peer"), "Wire_hgl::peer_hgl"),
            (Some("size"), "Wire_hgl::size_hgl"),
        ]
    );
}

/// NATIVE-7: what a header has no native type for is reported, and so is a
/// function of such a type.
#[test]
fn a_native_type_not_written_yet_is_reported_and_left_out() {
    let (found, reported) = provided(&[
        ("other.hgl", "module other\nexport native type Far\n"),
        (
            "wire.hgl",
            "module wire\n\
             use other::{Far}\n\
             native type Good\n\
             native type Zoned { zone: timezone }\n\
             native type Named { Named: i64 }\n\
             native type Holds { good: Good }\n\
             struct Pair { good: Good }\n\
             native const fn zoned(value: Zoned) -> i64\n\
             native const fn far(value: Far) -> i64\n\
             native const fn pair(value: Pair) -> i64\n\
             native const fn maybe(value: i64) -> Good?\n\
             native const fn good(value: i64) -> Good\n",
        ),
    ]);
    let said: Vec<_> = reported
        .iter()
        .map(|report| report.split_once("of the native ").expect(report).1)
        .collect();
    assert_eq!(
        said,
        [
            "type `Zoned` (whose `zone` is a value of `timezone`) yet",
            "type `Named` (whose property `Named` has its own name) yet",
            "type `Holds` (whose `good` is a value of `Good`) yet",
            "function `zoned` (a value of `Zoned`, which has no provider) yet",
            "function `far` (a value of `Far`, a native type of another module) yet",
            "function `pair` (a value of `Pair`, whose `good` is `Good`) yet",
            "function `maybe` (a value of `Good?`) yet",
        ]
    );
    let names: Vec<Vec<_>> = found
        .iter()
        .map(|provider| provider.functions.iter().map(|it| &*it.name).collect())
        .collect();
    assert_eq!(names, [vec!["Far"], vec!["Good", "good"]]);
}

/// NATIVE-7, TYPE-1: `bytes` is a type of the runtime library's own from format
/// 4 on. An earlier header has it as hgraph's, and is what the formats of its
/// time wrote, to the byte. What names it there, at any depth, is reported where
/// the program uses it, and the rest runs.
#[test]
fn a_header_of_an_earlier_format_keeps_hgraphs_bytes() {
    let one = "native const fn one() -> i64\ntest other { assert one() == 1 }\n";
    let sent = "convert<bytes>(\"a\")";
    for (format, declared, uses, refused, header) in [
        (
            1,
            "native const fn y(a: bytes) -> i64\nnative const fn all(a: list<bytes>) -> bytes?",
            format!("assert y({sent}) == 1"),
            "function `y`",
            "#include <hglrt/values.h>\n#include <hgraph/types/primitive_types.h>\n\
             #include <optional>\n\nnamespace hgl_native::demo_hgl::wires_hgl::n_\n{\n\
             ::hgraph::Int y_hgl(const ::hgraph::Bytes& a_hgl);\n\
             ::std::optional<::hgraph::Bytes> \
             all_hgl(const ::hglrt::list<::hgraph::Bytes>& a_hgl);\n\
             ::hgraph::Int one_hgl();\n}\n",
        ),
        (
            3,
            "struct Part { data: list<bytes> }\nnative const fn y(a: Part) -> i64",
            format!("assert y(Part(data: [{sent}])) == 1"),
            "function `y`",
            "#include <hglrt/values.h>\n#include <hgraph/types/primitive_types.h>\n\n\
             namespace hgl_native::demo_hgl::wires_hgl::n_\n{\nstruct Part_hgl\n{\n    \
             ::hglrt::list<::hgraph::Bytes> data_hgl;\n};\n\n\
             ::hgraph::Int y_hgl(const ::hgl_native::demo_hgl::wires_hgl::n_::Part_hgl& a_hgl);\n\
             ::hgraph::Int one_hgl();\n}\n",
        ),
        (
            3,
            // Neither function names `bytes`, and the type of both does.
            "native const fn count(w: Wire) -> i64\nnative const fn wire(n: i64) -> Wire\n\
             native type Wire { data: bytes }",
            "assert count(wire(1)) == 1".to_string(),
            "function `count`",
            "#include <cstddef>\n#include <hgraph/types/primitive_types.h>\n\
             #include <memory>\n\nnamespace hgl_native::demo_hgl::wires_hgl::n_\n{\n\
             struct Wire_hgl\n{\n    \
             /// What a value holds. The author defines it, and the functions below.\n    \
             struct data;\n\n    \
             static bool same(const data& lhs, const data& rhs);\n    \
             static ::std::size_t hash(const data& value);\n    \
             static ::hgraph::Str text(const data& value);\n    \
             static ::hgraph::Bytes data_hgl(const data& value);\n\n    \
             ::std::shared_ptr<const data> held;\n\n    \
             friend bool operator==(const Wire_hgl& lhs, const Wire_hgl& rhs)\n    {\n        \
             return lhs.held == rhs.held || (lhs.held && rhs.held && same(*lhs.held, *rhs.held));\n    \
             }\n};\n\n\
             ::hgraph::Int count_hgl(const ::hgl_native::demo_hgl::wires_hgl::n_::Wire_hgl& w_hgl);\n\
             ::hgl_native::demo_hgl::wires_hgl::n_::Wire_hgl wire_hgl(::hgraph::Int n_hgl);\n\
             ::hgraph::Int one_hgl();\n}\n",
        ),
    ] {
        let source = format!("module demo.wires\n{declared}\n{one}test uses {{ {uses} }}\n");
        let run = |format: u32| {
            let files = ProviderFiles {
                root: &|_| Ok("/lib".to_string()),
                header: &move |_| Committed::Format(format),
            };
            let (said, output) = written(&source, files);
            let blocked: Vec<_> = output.tests.iter().map(|it| it.blocked.is_some()).collect();
            let [native] = output.providers.as_slice() else {
                panic!("one provider");
            };
            (said, blocked, native.provider.text.clone())
        };
        let (said, blocked, text) = run(format);
        assert_eq!(
            text,
            format!(
                "// Written by hgl prepare, format {format}: the provider of module demo.wires \
                 for hgraph. Do not edit.\n#pragma once\n\n{header}"
            )
        );
        assert_eq!(blocked, [false, true], "{said:?}");
        let why =
            format!("native {refused} (its header has format {format}, whose `bytes` is hgraph's");
        assert!(
            said.iter().any(|said| said.contains(&why)),
            "{why}: {said:?}"
        );
        let (said, blocked, text) = run(FORMAT);
        assert_eq!((said, blocked), (vec![], vec![false, false]));
        // The format that has the library's `bytes`; a later one is of what these have not.
        assert_eq!(marked(text.as_bytes()), Some(4));
        assert!(text.contains("::hglrt::bytes"), "{text}");
        assert!(text.contains("#include <hglrt/bytes.h>\n"), "{text}");
        assert!(!text.contains("::hgraph::Bytes"), "{text}");
    }
}

/// NATIVE-7: a header of a format before native types names none, in a function
/// of one either. Its `bytes` is hgraph's all the same.
#[test]
fn a_header_that_leaves_a_native_type_out_names_it_nowhere() {
    let source = "module demo.wires\nnative type Wire { data: bytes }\n\
         native const fn count(w: Wire) -> i64\nnative const fn size(a: bytes) -> i64\n";
    for format in [1, 2] {
        let files = ProviderFiles {
            root: &|_| Ok("/lib".to_string()),
            header: &move |_| Committed::Format(format),
        };
        let (said, output) = written(source, files);
        assert_eq!(said, [""; 0]);
        let text = &output.providers[0].provider.text;
        assert_eq!(marked(text.as_bytes()), Some(1));
        assert!(!text.contains("Wire"), "{text}");
        assert!(
            text.contains("size_hgl(const ::hgraph::Bytes& a_hgl);"),
            "{text}"
        );
    }
}

/// NATIVE-7: a header of an earlier format is accepted, and a native type or
/// a function it leaves out is reported where the program uses it. A
/// declaration that nothing uses is no reason to report.
#[test]
fn a_header_of_an_earlier_format_leaves_a_native_type_out() {
    let declared = "module demo.wires\n\
         native type Wire { number: i64 }\n\
         native const fn wire(number: i64) -> Wire\n\
         native const fn one() -> i64\n";
    let used = format!(
        "{declared}fn made(n: i64) -> Wire => wire(n)\n\
         test uses {{ let seen = eval made(n: [1]) }}\n\
         test other {{ assert one() == 1 }}\n"
    );
    let run = |source: &str, committed: Committed| {
        let files = ProviderFiles {
            root: &|_| Ok("/lib".to_string()),
            header: &move |_| committed,
        };
        let (said, output) = written(source, files);
        let runs = output.tests.iter().filter(|test| test.blocked.is_none());
        let formats: Vec<_> = output
            .providers
            .iter()
            .map(|native| marked(native.provider.text.as_bytes()).unwrap())
            .collect();
        (said, runs.count(), formats)
    };
    for format in [1, 2] {
        let committed = Committed::Format(format);
        assert_eq!(run(declared, committed), (vec![], 0, vec![1]));
        let (said, runs, formats) = run(&used, committed);
        let why = format!(
            "(its header has format {format}, which leaves it out: `hgl prepare` writes it again)"
        );
        assert!(
            said.contains(&format!(
                "the hgraph target does not write the native type `Wire` {why} yet"
            )),
            "{said:?}"
        );
        assert!(said.iter().all(|said| said.contains(&why)), "{said:?}");
        assert_eq!((runs, formats), (1, vec![1]));
    }
    assert_eq!(run(&used, Committed::Format(FORMAT)), (vec![], 2, vec![3]));
    // LIB-12: the type, and a function of it, say why there is no provider.
    let files = ProviderFiles {
        root: &no_provider,
        ..kept()
    };
    let called = format!(
        "{declared}native const fn number_of(one: Wire) -> i64\n\
         test uses {{ assert number_of(wire(1)) == 1 }}\n"
    );
    let (said, output) = written(&called, files);
    assert!(output.tests.iter().all(|test| test.blocked.is_some()));
    assert!(!said.is_empty());
    let why = "(a source root given has no hgl.toml";
    assert!(said.iter().all(|said| said.contains(why)), "{said:?}");
}

/// TST-2, TYPE-3, NATIVE-6: the only use of the library's property
/// functions is through a test descendant of a production parent.
#[test]
fn a_test_leaf_keeps_its_native_dependency_out_of_production() {
    check_leaf_provider(true);
}

/// NATIVE-7: a production leaf can also be registered by a header alone.
#[test]
fn a_production_leaf_links_its_native_field_provider() {
    check_leaf_provider(false);
}

fn check_leaf_provider(test_only: bool) {
    let leaf = "struct Round : Shape { stream: Wire }";
    let declaration = if test_only {
        format!("test {{\n    {leaf}\n}}")
    } else {
        leaf.to_string()
    };
    let cases = format!("module cases\nuse base::{{Shape}}\nuse wires::{{Wire}}\n{declaration}\n");
    let (sources, program, mut diagnostics) = analysed(&[
        (
            "base.hgl",
            "module base\nexport abstract struct Shape { id: i64 }\n",
        ),
        (
            "wires.hgl",
            "module wires\nexport native type Wire { number: i64 }\n",
        ),
        ("cases.hgl", &cases),
        (
            "consumer.hgl",
            r#"module consumer
use base::{Shape}
struct Probe { item: Shape? = null }
test check_shape { assert Probe().item == null }
"#,
        ),
        (
            "main.hgl",
            r#"application live
fn present(const values: list<i64>) -> i64 {
    for value in values { yield 1s: value }
}
eval present(values: [1])
"#,
        ),
    ]);
    let lowered = hgl_lower::lower(
        &program,
        hgl_hgraph::CALLABLE_LIMITS,
        hgl_hgraph::RETURNING_PASSES,
        &mut diagnostics,
    );
    let output = hgl_hgraph::transpile_project(
        &lowered,
        &|_, _| None,
        kept(),
        hgl_hgraph::Entries::All,
        false,
        &|at| sources.file(at.file).name() == "wires.hgl",
        &mut diagnostics,
    );
    assert!(!diagnostics.has_errors(), "{diagnostics:?}");
    assert!(output.applications[0].blocked.is_none());
    let wires = output
        .units
        .iter()
        .find(|unit| unit.module == "wires")
        .unwrap();
    assert_eq!(wires.test_only, test_only);
    assert_eq!(output.executables[0].providers, [0]);
    assert_eq!(output.providers[0].provider.module, "wires");
    assert!(output.applications[0].providers.is_empty());
    assert!(!output.units.iter().any(|unit| unit.module == "cases"));
    let text = |path: &str| {
        &output
            .files
            .iter()
            .find(|file| file.path == path)
            .unwrap_or_else(|| panic!("missing {path}"))
            .text
    };
    assert!(text("modules/mod-cases.h").contains("type-cases.h"));
    assert!(text("modules/type-cases.h").contains("Round_hgl>::value_meta()"));
    if test_only {
        let consumer = text("modules/test-mod-consumer.cpp");
        assert!(consumer.contains("mod-cases.h"), "{consumer}");
        for path in ["modules/mod-base.h", "modules/mod-consumer.h"] {
            assert!(!text(path).contains("cases.h"), "{}", text(path));
        }
    } else {
        assert!(text("modules/mod-consumer.h").contains("type-cases.h"));
    }
}

/// TST-2, TYPE-14, NATIVE-7: a generic leaf is registered even when
/// the parent field is null. Its native dependency follows that registration.
#[test]
fn a_generic_leaf_registration_keeps_its_view_and_provider() {
    for (test_only, inherited) in [(true, false), (false, false), (false, true)] {
        let leaf = if inherited {
            "struct Round<T> : Shape<T> { extra: i64 }"
        } else {
            "struct Round<T> : Shape<T> { stream: Held }"
        };
        let declaration = if test_only {
            format!("test {{\n    {leaf}\n}}")
        } else {
            leaf.to_string()
        };
        let leaf_import = if inherited { "" } else { "use held::{Held}\n" };
        let cases = format!("module cases\nuse base::{{Shape}}\n{leaf_import}{declaration}\n");
        let argument = if inherited { "Held" } else { "i64" };
        let held_import = if inherited { "use held::{Held}\n" } else { "" };
        let local_test_type = if test_only {
            "test { struct Spare { item: Shape<i64>? = null } }\n"
        } else {
            ""
        };
        let consumer = format!(
            "module consumer\nuse base::{{Shape}}\n{held_import}\
             export struct Probe {{ item: Shape<{argument}>? = null }}\n{local_test_type}"
        );
        let (sources, program, mut diagnostics) = analysed(&[
            (
                "base.hgl",
                "module base\nexport abstract struct Shape<T> { id: T }\n",
            ),
            (
                "wires.hgl",
                "module wires\nexport native type Wire { number: i64 }\n",
            ),
            (
                "held.hgl",
                "module held\nuse wires::{Wire}\nexport struct Held { wire: Wire }\n",
            ),
            ("cases.hgl", &cases),
            ("consumer.hgl", &consumer),
            (
                "suite.hgl",
                r#"module suite
use consumer::{Probe}
test check_shape { assert Probe().item == null }
"#,
            ),
            (
                "main.hgl",
                r#"application live
use consumer::{Probe}
fn present(const probe: Probe) -> bool { yield 1s: probe.item == null }
eval present(probe: Probe())
"#,
            ),
        ]);
        let lowered = hgl_lower::lower(
            &program,
            hgl_hgraph::CALLABLE_LIMITS,
            hgl_hgraph::RETURNING_PASSES,
            &mut diagnostics,
        );
        let output = hgl_hgraph::transpile_project(
            &lowered,
            &|_, _| None,
            kept(),
            hgl_hgraph::Entries::All,
            false,
            &|at| matches!(sources.file(at.file).name(), "wires.hgl" | "held.hgl"),
            &mut diagnostics,
        );
        assert!(!diagnostics.has_errors(), "{diagnostics:?}");
        assert!(output.applications[0].blocked.is_none());
        let registration = if inherited {
            "Round_hgl<::hgl::held_hgl::m_::Held_hgl>>::value_meta()"
        } else {
            "Round_hgl<::hgraph::Int>>::value_meta()"
        };
        let file = |path: &str| {
            &output
                .files
                .iter()
                .find(|file| file.path == path)
                .unwrap_or_else(|| panic!("missing {path}"))
                .text
        };
        let production = file("modules/mod-consumer.h");
        assert_eq!(
            production.contains(registration),
            !test_only,
            "{production}"
        );
        assert_eq!(
            production.contains("type-cases.h"),
            !test_only,
            "{production}"
        );
        assert!(
            !output
                .files
                .iter()
                .any(|file| file.path == "modules/test-leaves-consumer.h")
        );
        assert_eq!(output.providers[0].provider.module, "wires");
        assert_eq!(output.executables[0].providers, [0]);
        if test_only {
            assert!(output.applications[0].providers.is_empty());
            assert!(file("modules/test-mod-suite.cpp").contains("test-leaves-suite.h"));
            assert!(file("modules/test-leaves-suite.h").contains(registration));
        } else {
            assert_eq!(output.applications[0].providers, [0]);
        }
    }
}

/// NATIVE-6, TYPE-9: a native type is a scalar of a struct's bundle, alone and
/// nullable, so a struct that holds one is written as connections, whole,
/// nullable and generic.
#[test]
fn a_struct_holds_a_native_type() {
    let source = "module demo.wires\n\
         native type Wire { number: i64 }\n\
         struct Output { stream: Wire\n spare: Wire?\n data: str }\n\
         struct Held<T> { it: T\n n: i64 }\n\
         fn parts(one: atomic<Output>) -> Output { when { return one } }\n\
         fn maybe(one: atomic<Output>) -> Output? { when { return one } }\n\
         fn held(it: Wire) -> atomic<Held<Wire>> { when { return Held(it: it, n: 1) } }\n\
         fn stream(one: Output) -> i64 => one.stream.number\n";
    let (said, output) = written(source, kept());
    assert_eq!(said, [""; 0]);
    let types = output
        .files
        .iter()
        .find(|file| file.path == "modules/type-demo-wires.h")
        .expect("the types header is written");
    let theirs = "::hgl_native::demo_hgl::wires_hgl::n_::Wire_hgl";
    // What hgraph is told of the type comes before the struct that asks it.
    let places: Vec<_> = [
        format!("struct hgraph::scalar_descriptor<{theirs}>"),
        format!("::hgraph::Field<\"stream\", {theirs}>"),
        format!("::hgraph::Field<\"spare\", ::hgraph::Optional<{theirs}>>"),
    ]
    .iter()
    .map(|part| {
        types
            .text
            .find(part)
            .unwrap_or_else(|| panic!("{part} in {}", types.text))
    })
    .collect();
    assert!(places.is_sorted(), "{places:?} in {}", types.text);
}

/// NATIVE-6, NATIVE-7: the program's type is the provider's own. The types
/// header of its module tells the library of it, once. A property and a
/// function that gives one or takes a struct are read through the module's
/// functions, and the check asks the provider for each function.
#[test]
fn a_program_names_the_providers_type() {
    let source = "module demo.wires\n\
         struct Address { host: str }\n\
         native type Wire { peer: Address }\n\
         native const fn wire(peer: Address) -> Wire\n\
         native const fn number_of(one: Wire) -> i64\n\
         test uses {\n    let one = wire(Address(host: \"a\"))\n    \
         assert one.peer.host == \"a\"\n    assert number_of(one) == 1\n}\n";
    let (said, output) = written(source, kept());
    assert_eq!(said, [""; 0]);
    let file = |path: &str| {
        let found = output.files.iter().find(|file| file.path == path);
        &found.unwrap_or_else(|| panic!("{path} is written")).text
    };
    let theirs = "::hgl_native::demo_hgl::wires_hgl::n_::Wire_hgl";
    let types = file("modules/type-demo-wires.h");
    assert!(
        types.contains("#include \"/lib/demo/wires.hpp\"\n"),
        "{types}"
    );
    for traits in [
        format!("struct hglrt::value_form<{theirs}>"),
        format!("struct std::hash<{theirs}>"),
        format!("struct hgraph::scalar_descriptor<{theirs}>"),
    ] {
        assert_eq!(types.matches(&traits).count(), 1, "{types}");
    }
    let unit = file("modules/mod-demo-wires.cpp");
    for part in [
        "::hglrt::provided<&::hgl::demo_hgl::wires_hgl::m_::p_::Wire_hgl::peer_hgl>(one_hgl, ",
        "::hglrt::provided<&::hgl::demo_hgl::wires_hgl::m_::wire_hgl>(",
        "::hglrt::provided<&::hgl_native::demo_hgl::wires_hgl::n_::number_of_hgl>(one_hgl)",
        "the native function `demo.wires::wire` gives no value",
    ] {
        assert!(unit.contains(part), "{part} in {unit}");
    }
    let [native] = output.providers.as_slice() else {
        panic!("one module has a provider: {:?}", output.providers);
    };
    let check = file(&native.check);
    for member in ["same", "hash", "text", "peer_hgl"] {
        assert!(
            check.contains(&format!("= &{theirs}::{member};\n")),
            "{check}"
        );
    }
}

/// The unit that `source`, of module `demo.wires`, gives.
fn unit(source: &str) -> String {
    let (said, output) = written(source, kept());
    assert_eq!(said, [""; 0]);
    let mut files = output.files.into_iter();
    let unit = files.find(|file| file.path == "modules/mod-demo-wires.cpp");
    unit.expect("the module's unit is written").text
}

/// NATIVE-6, NATIVE-7 (#2868): what the library's functions convert has their
/// header in its unit, also where the call stands in the result or in an
/// argument alone. What crosses as it is needs none.
#[test]
fn a_conversion_has_the_librarys_header() {
    let library = "#include <hglrt/channel_calls.h>\n";
    let read = unit(
        "module demo.wires\nstruct Address { port: i64 }\n\
         native type Wire { peers: list<Address> }\n\
         const fn port(w: Wire) -> i64 => w.peers[0].port\n",
    );
    assert!(read.contains("return ::hglrt::channels::within("), "{read}");
    assert!(read.contains(library), "{read}");
    let sent = unit(
        "module demo.wires\nstruct Address { port: i64 }\n\
         native const fn count(of: list<Address>) -> i64\n\
         struct Many { all: list<Address> }\n\
         native const fn total(of: Many) -> i64\n\
         const fn both(of: Many) -> i64 => total(of)\n",
    );
    assert!(sent.contains("::hglrt::channels::within("), "{sent}");
    assert!(sent.contains(library), "{sent}");
    let plain = unit(
        "module demo.wires\nstruct Address { port: i64 }\n\
         native type Wire { peer: Address }\n\
         const fn port(w: Wire) -> i64 => w.peer.port\n",
    );
    assert!(!plain.contains("::hglrt::channels::"), "{plain}");
    assert!(!plain.contains(library), "{plain}");
}

/// NATIVE-6, TYPE-16i: even a scalar-only struct needs the removal
/// check when its delta comes from a property with no channel in the unit.
#[test]
fn a_delta_property_includes_the_removal_check() {
    let read = unit(
        "module demo.wires\nstruct Point { x: i64 }\n\
         native type Wire { update: delta<Point> }\n\
         native const fn wire() -> Wire\n\
         const fn latest() -> delta<Point> => wire().update\n",
    );
    assert!(read.contains("::hglrt::channels::lost_fields<"), "{read}");
    assert!(
        read.contains("#include <hglrt/channel_calls.h>\n"),
        "{read}"
    );
}

/// NATIVE-7, TYPE-16: a function returning a native type can be the only
/// declaration that needs the delta of a struct in its argument.
#[test]
fn a_native_result_keeps_the_argument_structs_delta() {
    let (found, reported) = provided(&[(
        "m.hgl",
        "module demo.wires\nstruct Point { x: i64 }\n\
         struct Packet { update: delta<Point> }\n\
         native type Wire { id: i64 }\n\
         native const fn make(packet: Packet) -> Wire\n",
    )]);
    assert_eq!(reported, [""; 0]);
    let header = &found[0].text;
    let (before, _) = header
        .split_once("Point_hgl::delta update_hgl;")
        .expect(header);
    assert!(before.contains("struct delta\n"), "{header}");
    assert!(header.contains("make_hgl("), "{header}");
}

/// NATIVE-6, NATIVE-7 (#2868): a header with no adaptor includes what defines
/// a `result`, for a property and for a struct that a function gives or takes.
/// An adaptor's header has it of the connector, and keeps its bytes.
#[test]
fn a_header_that_names_a_result_has_its_definition() {
    let failure = "#include <hglrt/failure.h>\n";
    for declared in [
        "native type Wire { outcome: result<i64, error> }\n",
        "native type Wire { outcomes: tuple<i64, result<i64, error>> }\n",
        "struct Reply { outcome: result<i64, error> }\n\
         native const fn reply(n: i64) -> Reply\n",
        "struct Reply { outcome: result<i64, error> }\n\
         native const fn number(of: Reply) -> i64\n",
    ] {
        let source = format!("module demo.wires\n{declared}");
        let (found, reported) = provided(&[("wires.hgl", &source)]);
        assert_eq!(reported, [""; 0]);
        let text = &found[0].text;
        assert!(text.contains("::hglrt::result<::hgraph::Int>"), "{text}");
        assert_eq!(text.matches(failure).count(), 1, "{text}");
        assert!(text.contains(", format 3:"), "{text}");
    }
    let (found, reported) = provided(&[(
        "wires.hgl",
        "module demo.wires\n\
         channel heard() -> result<i64, error>\n\
         native adaptor socket serves heard\n",
    )]);
    assert_eq!(reported, [""; 0]);
    let text = &found[0].text;
    assert!(text.contains("::hglrt::result<::hgraph::Int>"), "{text}");
    assert!(!text.contains(failure), "{text}");
}

/// EXPR-2, NATIVE-6 (#2868): a property is read by its provider's function,
/// which may fail, so it is held before a later argument that may fail too,
/// also inside another expression. A struct's field cannot fail.
#[test]
fn a_property_that_may_fail_is_read_in_order() {
    let text = unit(
        "module demo.wires\nenum Side { near, far }\n\
         struct Peer { side: Side }\n\
         native type Wire { side: Side\n peer: Peer }\n\
         const fn pick(side: Side, n: i64) -> i64 => n\n\
         const fn first(pair: tuple<Side, i64>, n: i64) -> i64 => n\n\
         const fn alone(w: Wire, xs: list<i64>, i: i64) -> i64 => pick(w.side, xs[i])\n\
         const fn inside(w: Wire, xs: list<i64>, i: i64) -> i64 => first((w.side, 1), xs[i])\n\
         const fn field(w: Wire, xs: list<i64>, i: i64) -> i64 => pick(w.peer.side, xs[i])\n\
         const fn plain(p: Peer, xs: list<i64>, i: i64) -> i64 => pick(p.side, xs[i])\n",
    );
    let body = |name: &str| {
        let start = text.find(&format!("\n// {name}("));
        let start = start.unwrap_or_else(|| panic!("{name} in {text}"));
        &text[start..start + text[start..].find("\n}\n").expect("the body ends")]
    };
    for (name, property) in [("alone", "side"), ("inside", "side"), ("field", "peer")] {
        let body = body(name);
        let read = body.find(&format!("::p_::Wire_hgl::{property}_hgl>(w_hgl, "));
        let item = body.find("::hglrt::item(");
        assert!(read.is_some() && read < item, "{body}");
        assert!(body.contains(" argument_00_ = "), "{body}");
        assert!(body.contains("(argument_00_, argument_01_)"), "{body}");
    }
    // ERR-17: even the single fallible index precedes the call site.
    // The plain field can still be borrowed.
    let plain = body("plain");
    assert!(
        plain.contains("& argument_00_ = (p_hgl).side_hgl;"),
        "{plain}"
    );
    assert!(
        plain.find("::hglrt::item(").unwrap() < plain.find("CallSite call_site_").unwrap(),
        "{plain}"
    );
}

/// EXPR-2, FN-15, EXPR-18, NATIVE-6: a property that is a place's key is held
/// before a later argument or the value, and the entry is looked up after it.
#[test]
fn a_property_that_is_a_key_is_held_before_the_value() {
    let text = unit(
        "module demo.wires\nenum Side { near, far }\n\
         native type Wire { side: Side }\n\
         const fn bump(var n: i64, by: i64) { n += by }\n\
         const fn given(w: Wire, z: i64) {\n\
         var d: dict<Side, i64> = {:}\n bump(d[w.side], 1 // z)\n}\n\
         const fn assigned(w: Wire, z: i64) {\n\
         var d: dict<Side, i64> = {:}\n d[w.side] = 1 // z\n}\n\
         const fn compound(w: Wire, z: i64) {\n\
         var d: dict<Side, i64> = {:}\n d[w.side] += 1 // z\n}\n",
    );
    for name in ["given", "assigned", "compound"] {
        let start = text.find(&format!("\n// {name}("));
        let start = start.unwrap_or_else(|| panic!("{name} in {text}"));
        let body = &text[start..start + text[start..].find("\n}\n").expect("the body ends")];
        let key = body.find("key_00_ = ").expect("the key is held");
        let read = body.find("::p_::Wire_hgl::side_hgl>(w_hgl, ");
        let value = body.find("::hglrt::floordiv__i64_i64");
        assert!(Some(key) < read && read < value, "{body}");
        assert!(body.contains("(d_hgl, key_00_, [] {"), "{body}");
        if name != "assigned" {
            let lookup = body.rfind("::hglrt::entry_at(d_hgl, key_00_, [] {");
            assert!(value < lookup, "{body}");
        }
    }
}
