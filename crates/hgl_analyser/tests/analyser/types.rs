//! The types a program writes: what each means, and what it may be made
//! of.

use crate::common;

use common::{Checked, check, module};
use hgl_analyser::{Detail, Type};

/// No findings.
const NONE: [&str; 0] = [];

/// Every type written in module `m`, as HGL writes it, in source order.
fn written(checked: &Checked) -> Vec<String> {
    checked
        .program
        .module("m")
        .expect("module m exists")
        .written
        .iter()
        .map(|written| written.ty.to_string())
        .collect()
}

/// What was read of the declaration `name` of module `m`.
fn detail<'a>(checked: &'a Checked, name: &str) -> &'a Detail {
    let module = checked.program.module("m").expect("module m exists");
    let index = module
        .declarations
        .iter()
        .position(|declaration| declaration.name == name)
        .expect("the declaration exists");
    &module.details[index]
}

/// The signature of the callable `name` of module `m`, as text.
fn signature(checked: &Checked, name: &str) -> String {
    match detail(checked, name) {
        Detail::Callable(signature) => signature.to_string(),
        other => panic!("{name} is {other:?}"),
    }
}

/// TYPE-9: "`atomic<V>` stops expansion at a complete ordinary V. For
/// non-composite S, `atomic<S>` normalizes to S before matching,
/// recursively."
///
/// A composite is what temporalization expands: a tuple, a struct, a
/// list, a dictionary and a set. Any other type is its own atomic.
#[test]
fn an_atomic_of_what_is_no_composite_is_that_type() {
    let checked = module(concat!(
        "struct Quote { bid: f64 }\n",
        "enum Side { buy, sell }\n",
        // Each is the type inside.
        "fn whole(a: atomic<i64>, b: atomic<str>, c: atomic<Side>, d: atomic<result<i64, str>>,\n",
        "    e: atomic<delta<set<i64>>>, f: atomic<i64?>) -> atomic<bool> {\n",
        "    when { return true }\n",
        "}\n",
        // Each stays an atomic: its payload is a composite, or a
        // nullable of one.
        "fn held(a: atomic<Quote>, b: atomic<list<i64>>, c: atomic<tuple<i64, str>>,\n",
        "    d: atomic<set<i64>>, e: atomic<dict<str, i64>>, f: atomic<Quote?>)\n",
        "    -> atomic<Quote> {\n",
        "    when { return a }\n",
        "}\n",
        // A generic parameter's stays as written, and is formed again
        // with what the parameter is: `T` is an `i64` here, and a
        // `Quote` there.
        "fn kept<T>(value: atomic<T>) -> atomic<T> {\n",
        "    when { return value }\n",
        "}\n",
        "fn number(value: i64) -> i64 => kept(value)\n",
        "fn quote(value: atomic<Quote>) -> atomic<Quote> => kept(value)\n",
        // An `i64` is no `atomic<Quote>`.
        "fn wrong(value: i64) -> atomic<Quote> => kept(value)\n",
    ));
    assert_eq!(checked.summary(), ["m.hgl:18:47 type/type.mismatch EXPR-5"]);
    assert_eq!(
        signature(&checked, "whole"),
        "(a: i64, b: str, c: Side, d: result<i64, str>, e: delta<set<i64>>, f: i64?) -> bool"
    );
    assert_eq!(
        signature(&checked, "held"),
        concat!(
            "(a: atomic<Quote>, b: atomic<list<i64>>, c: atomic<tuple<i64, str>>, ",
            "d: atomic<set<i64>>, e: atomic<dict<str, i64>>, f: atomic<Quote?>) ",
            "-> atomic<Quote>"
        )
    );
    assert_eq!(
        signature(&checked, "kept"),
        "<T>(value: atomic<T>) -> atomic<T>"
    );
}

/// TYPE-9: "`atomic<V>` stops expansion at a complete ordinary V". A
/// field of an atomic struct is that field of each whole value: an
/// atomic of the field's type, which is the type itself where it is no
/// composite. A field the struct does not have is reported.
#[test]
fn a_field_of_an_atomic_struct_is_an_atomic_of_its_type() {
    let checked = module(concat!(
        "struct Quote { bid: f64 }\n",
        "struct Order { quote: Quote }\n",
        "fn bid(order: atomic<Order>) -> f64 => order.quote.bid\n",
        "fn whole(order: atomic<Order>) -> atomic<Quote> => order.quote\n",
        "fn open(order: atomic<Order>) -> Quote => order.quote\n",
        "fn missing(order: atomic<Order>) -> f64 => order.ask\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:6:43 type/type.mismatch EXPR-5",
            "m.hgl:7:50 name/member.unknown EXPR-7",
        ]
    );
}

// ---- What a written type means ----

/// The grammar's `type`, TYPE-1 and TYPE-2: every form of type is read,
/// and written back as HGL writes it, a constant bound by its canonical
/// value (TYPE-18, FMT-5).
#[test]
fn every_form_of_type_is_read() {
    let checked = module(concat!(
        "struct Quote { bid: f64 }\n",
        "struct Box<T> { value: T }\n",
        "enum Side { buy, sell }\n",
        "native type Handle\n",
        "fn scalars(a: bool, b: i64, c: f64, d: str, e: bytes, f: any, g: date, h: time,\n",
        "    i: datetime, j: duration, k: civil_datetime, l: timezone, m: zoned_datetime,\n",
        "    n: zoned_time) {}\n",
        "native fn shapes<T>(a: tuple<i64, str>, b: list<f64>, c: set<str>, d: dict<str, f64>,\n",
        "    e: rolling_window<f64, 5m>, ref f: f64, g: signal, h: atomic<Quote>,\n",
        "    i: result<f64, error>, j: error, k: delta<set<i64>>, l: T, m: f64?)\n",
        "    -> list<dict<str, Box<Quote>>>\n",
        "fn named(a: Quote, b: Box<i64>, c: Side, d: Handle) {}\n",
    ));
    assert_eq!(checked.summary(), NONE);
    assert_eq!(
        signature(&checked, "scalars"),
        "(a: bool, b: i64, c: f64, d: str, e: bytes, f: any, g: date, h: time, i: datetime, \
         j: duration, k: civil_datetime, l: timezone, m: zoned_datetime, n: zoned_time)"
    );
    // TYPE-18, FMT-5: a duration bound is written as FMT-5 writes a
    // duration.
    assert_eq!(
        signature(&checked, "shapes"),
        "<T>(a: tuple<i64, str>, b: list<f64>, c: set<str>, d: dict<str, f64>, \
         e: rolling_window<f64, 5m>, ref f: f64, g: signal, h: atomic<Quote>, i: result<f64, error>, \
         j: error, k: delta<set<i64>>, l: T, m: f64?) -> list<dict<str, Box<Quote>>>"
    );
    assert_eq!(
        signature(&checked, "named"),
        "(a: Quote, b: Box<i64>, c: Side, d: Handle)"
    );
}

/// What is read of a declaration: a callable's generic parameters,
/// parameters and result (FN-1, FN-8, GEN-10, GEN-13), and a struct's
/// parents and members (TYPE-3, TYPE-4).
#[test]
fn a_declarations_types_are_recorded() {
    let checked = module(concat!(
        "abstract struct Base<T> { id: T }\n",
        "struct Quote<T> : Base<T> {\n",
        "    bid: f64\n",
        "    ask: f64 = 0.0\n",
        "    id = 7\n",
        "    time: datetime?\n",
        "}\n",
        "const fn scale<const N: i64>(value: f64, factor: f64 = 2.0) -> list<f64, N> => [for i in 0..<N: value]\n",
        "fn sink(value: f64, const depth: i64 = 3) {}\n",
        "operator fuse<T, ...Rest{1:4}, ...Named>(first: T, rest: ...Rest, named: ...{Named}) -> str\n",
        "native fn collect<...Ts>(items: ...Ts) -> list<any>\n",
    ));
    assert_eq!(checked.summary(), NONE);
    assert_eq!(
        signature(&checked, "scale"),
        "<const N: i64>(value: f64, factor: f64 = ...) -> list<f64, N>"
    );
    // FN-1: "an omitted result arrow means outputless".
    assert_eq!(
        signature(&checked, "sink"),
        "(value: f64, const depth: i64 = ...)"
    );
    assert_eq!(
        signature(&checked, "fuse"),
        "<T, ...Rest{1:4}, ...Named>(first: T, rest: ...Rest, named: ...{Named}) -> str"
    );
    assert_eq!(
        signature(&checked, "collect"),
        "<...Ts>(items: ...Ts) -> list<any>"
    );

    let Detail::Struct(quote) = detail(&checked, "Quote") else {
        panic!("Quote is a struct");
    };
    let parents: Vec<String> = quote.parents.iter().map(Type::to_string).collect();
    assert_eq!(parents, ["Base<T>"]);
    // TYPE-4: `id = 7` has no type; it overrides a parent's default.
    // LEX-9: `time` is a member name here.
    let fields: Vec<String> = quote
        .fields
        .iter()
        .map(|field| {
            format!(
                "{}: {}{}",
                field.name,
                field.ty.as_ref().map_or("-".to_string(), Type::to_string),
                if field.has_default { " = ..." } else { "" }
            )
        })
        .collect();
    assert_eq!(
        fields,
        [
            "bid: f64",
            "ask: f64 = ...",
            "id: - = ...",
            "time: datetime?"
        ]
    );
    let Detail::Struct(base) = detail(&checked, "Base") else {
        panic!("Base is a struct");
    };
    assert!(base.parents.is_empty());
    assert_eq!(base.generics.len(), 1);
    assert_eq!(
        base.fields[0].ty.as_ref().map(Type::to_string).as_deref(),
        Some("T")
    );
}

/// Types are read wherever they are written, each once: in signatures,
/// fields, locals, anonymous functions, constructors, constraints and
/// tests. A type inside another is part of it.
#[test]
fn types_are_read_wherever_they_are_written() {
    let checked = module(concat!(
        "struct Box<T> { value: T }\n",
        "fn node<T>(value: T) -> i64 requires T in {i64, f64} {\n",
        "    state held: list<i64, 4> = [0, 0, 0, 0]\n",
        "    cache seen: set<str> = {,}\n",
        "    when {\n",
        "        let boxed: Box<i64> = Box<i64>(value: 1)\n",
        "        var total: i64\n",
        "        let change = delta<set<i64>>(added: {,})\n",
        "        let added = (fn(x: i64) -> i64 => x + 1)(1)\n",
        "        return 0\n",
        "    }\n",
        "}\n",
        "test reads { let pair: tuple<i64, str> = (1, \"a\") }\n",
    ));
    assert_eq!(checked.summary(), NONE);
    assert_eq!(
        written(&checked),
        [
            "T",
            "T",
            "i64",
            "T",
            "i64",
            "f64",
            "list<i64, 4>",
            "set<str>",
            "Box<i64>",
            "Box<i64>",
            "i64",
            "delta<set<i64>>",
            "i64",
            "i64",
            "tuple<i64, str>",
        ]
    );
}

/// UNIT-4: "Types have module-qualified nominal identity ... An alias
/// does not create a new identity. Referencing the same public type
/// through two imports preserves one identity and its generic
/// arguments."
#[test]
fn a_type_is_one_type_however_it_is_reached() {
    let checked = check(&[
        (
            "lib.hgl",
            concat!(
                "module lib\n",
                "export struct Quote { bid: f64 }\n",
                "export struct Box<T> { value: T }\n",
            ),
        ),
        (
            "other.hgl",
            "module other\nexport struct Quote { bid: f64 }\n",
        ),
        (
            "m.hgl",
            concat!(
                "module m\n",
                "use lib as l\n",
                "use other as o\n",
                "fn aliased(a: l::Quote, b: l::Box<i64>, c: l::Box<f64>, d: o::Quote) {}\n",
            ),
        ),
        (
            "part.hgl",
            concat!(
                "module m part second\n",
                "use lib::{Quote, Box}\n",
                "fn imported(a: Quote, b: Box<i64>) {}\n",
            ),
        ),
    ]);
    assert_eq!(checked.summary(), NONE);
    let parameters = |name: &str| match detail(&checked, name) {
        Detail::Callable(signature) => signature
            .parameters
            .iter()
            .map(|parameter| parameter.ty.clone())
            .collect::<Vec<Type>>(),
        other => panic!("{name} is {other:?}"),
    };
    let aliased = parameters("aliased");
    let imported = parameters("imported");
    // One identity through an alias and through a selective import.
    assert_eq!(aliased[0], imported[0]);
    assert_eq!(aliased[1], imported[1]);
    // The generic arguments are part of it.
    assert_ne!(aliased[1], aliased[2]);
    // The declaring module is part of it: two modules' `Quote` are two
    // types, though both are written `Quote`.
    assert_ne!(aliased[0], aliased[3]);
    assert_eq!(aliased[0].to_string(), aliased[3].to_string());
}

// ---- Names in type positions ----

/// A name in a type position names a struct, an enum, a native type or
/// a generic parameter that is a type. GEN-13: "A generic parameter
/// denotes a type, type pack, or compile-time ordinary value." GEN-2: "A
/// type pack is a sequence, not a singular source type."
#[test]
fn a_name_in_a_type_position_is_a_type() {
    let checked = module(concat!(
        "struct Quote { bid: f64 }\n",
        "const fn helper() -> i64 => 1\n",
        "operator fuse(left: str, right: str) -> str\n",
        // A function, an operator, a local.
        "fn f1(value: helper) {}\n",
        "fn f2(value: fuse) {}\n",
        "const fn f3() -> i64 {\n",
        "    let size = 3\n",
        "    let items: list<size> = []\n",
        "    return 0\n",
        "}\n",
        // A value parameter and a type pack as one type.
        "fn f4<const N: i64>(value: N) {}\n",
        "fn f5<...Ts>(value: Ts, rest: list<Ts>) {}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:5:14 type/type.not_a_type UNIT-10",
            "m.hgl:6:14 type/type.not_a_type UNIT-10",
            "m.hgl:9:21 type/type.not_a_type UNIT-10",
            "m.hgl:12:28 type/type.not_a_type GEN-13",
            "m.hgl:13:21 type/type.not_a_type GEN-2",
            "m.hgl:13:36 type/type.not_a_type GEN-2",
        ]
    );
    let messages: Vec<&str> = checked
        .findings
        .iter()
        .map(|finding| finding.message.as_str())
        .collect();
    assert_eq!(
        messages,
        [
            "`helper` is a value function, not a type",
            "`fuse` is an operator, not a type",
            "`size` is a `let`, not a type",
            "`N` is a generic value parameter, not a type",
            "`Ts` is a type pack: a sequence of types, not one type",
            "`Ts` is a type pack: a sequence of types, not one type",
        ]
    );
}

/// The parser reads a lone name among generic arguments as a type
/// (`generic_argument = type | const_expression`). One that names a
/// value, a local or a parameter, is a constant argument. GEN-8: "The
/// value a call gives a generic value parameter is a compile-time
/// constant ... Any other rejects": a local and a parameter are known
/// only when the program runs, and each is rejected where it is written
/// (`generic.argument_constant`).
#[test]
fn a_value_name_among_generic_arguments_is_a_constant() {
    let checked = module(concat!(
        "struct Sized<const N: i64> { width: i64 }\n",
        "const fn made(count: i64) -> i64 {\n",
        "    let n = 3\n",
        "    let first: Sized<n> = Sized<n>(width: 0)\n",
        "    let second: Sized<count> = Sized<count>(width: 0)\n",
        "    return 0\n",
        "}\n",
        // A function is no value by its name alone.
        "const fn seed() -> i64 => 7\n",
        "fn named(sized: Sized<seed>) {}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:5:22 type/generic.argument_constant GEN-8",
            "m.hgl:5:33 type/generic.argument_constant GEN-8",
            "m.hgl:6:23 type/generic.argument_constant GEN-8",
            "m.hgl:6:38 type/generic.argument_constant GEN-8",
            "m.hgl:10:23 type/type.not_a_type UNIT-10",
        ]
    );
    let all = written(&checked);
    assert!(all.contains(&"Sized<n>".to_string()), "{all:?}");
    assert!(all.contains(&"Sized<count>".to_string()), "{all:?}");
}

/// UNIT-10: a parameter's type is read in the scope around the
/// parameters, so it does not see them: a name there that only a
/// parameter has is one nothing binds (`name.unknown`).
#[test]
fn a_parameters_type_does_not_see_the_parameters() {
    let checked = module("fn sized(value: i64, other: value) {}\n");
    assert_eq!(checked.summary(), ["m.hgl:2:29 name/name.unknown UNIT-10",]);
    assert_eq!(checked.prelude_names("m"), ["value"]);
    assert_eq!(signature(&checked, "sized"), "(value: i64, other: _)");
}

/// The places a generic parameter may be named: a type parameter as a
/// type; a type pack after `...`, in `...{ }` (FN-8), and as a generic
/// argument; a value parameter as a size and as a generic argument.
#[test]
fn a_generic_parameter_is_named_where_its_kind_fits() {
    let checked = module(concat!(
        "struct Row<...Ts> { width: i64 }\n",
        "struct Grid<const N: i64, const M: i64> { cells: list<f64, N> }\n",
        "fn types<T>(value: T, items: list<T>) -> T => value\n",
        "fn packs<...Ts, ...Ks>(rest: ...Ts, named: ...{Ks}) -> Row<...Ts> { when {} }\n",
        "fn values<const N: i64, const M: i64>(grid: Grid<N, M>, flat: list<f64, N * M>) {}\n",
        // UNIT-10: a name nothing binds is reported, and its type is
        // not known.
        "fn open(value: Missing, items: list<Missing<i64>>) {}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:7:16 name/name.unknown UNIT-10",
            "m.hgl:7:37 name/name.unknown UNIT-10",
        ]
    );
    assert_eq!(
        signature(&checked, "packs"),
        "<...Ts, ...Ks>(rest: ...Ts, named: ...{Ks}) -> Row<Ts>"
    );
    assert_eq!(
        signature(&checked, "values"),
        "<const N: i64, const M: i64>(grid: Grid<N, M>, flat: list<f64, N * M>)"
    );
    assert_eq!(signature(&checked, "open"), "(value: _, items: list<_>)");
    assert_eq!(checked.prelude_names("m"), ["Missing"]);
}

/// GEN-2: "A generic struct application supplies all arguments ...
/// Partial applications, generic defaults, and `_` struct arguments are
/// not admitted." GEN-10: a cardinality bounds how many a pack takes.
#[test]
fn a_generic_type_is_given_the_arguments_it_declares() {
    let checked = module(concat!(
        "struct Quote { bid: f64 }\n",
        "enum Side { buy, sell }\n",
        "struct Box<T> { value: T }\n",
        "struct Pair<A, B> { first: A\n second: B }\n",
        "struct Row<...Ts> { width: i64 }\n",
        "struct Wide<T, ...Ts{1:2}> { first: T }\n",
        // As many as declared; none where none are needed.
        "fn good(a: Box<i64>, b: Pair<i64, str>, c: Row, d: Row<i64, str, f64>,\n",
        "    e: Wide<i64, str>, f: Wide<i64, str, f64>) {}\n",
        // None, too many, too few, and some for a type that takes none.
        "fn bare(a: Box) {}\n",
        "fn many(a: Box<i64, str>) {}\n",
        "fn few(a: Pair<i64>) {}\n",
        "fn plain(a: Quote<i64>, b: Side<i64>) {}\n",
        "fn bounded(a: Wide<i64>, b: Wide<i64, i64, i64, i64>) {}\n",
        "fn parameter<T>(a: T<i64>) {}\n",
        // A parent, a field and a constructor are no different.
        "abstract struct Base<T> { id: T }\n",
        "struct Child : Base { boxes: list<Box> }\n",
        "const fn made() -> Box<i64> => Box<i64, i64>(value: 1)\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:11:12 type/generic.argument_count GEN-2",
            "m.hgl:12:12 type/generic.argument_count GEN-2",
            "m.hgl:13:11 type/generic.argument_count GEN-2",
            "m.hgl:14:13 type/generic.argument_count GEN-2",
            "m.hgl:14:28 type/generic.argument_count GEN-2",
            "m.hgl:15:15 type/generic.argument_count GEN-2",
            "m.hgl:15:29 type/generic.argument_count GEN-2",
            "m.hgl:16:20 type/generic.argument_count GEN-13",
            "m.hgl:18:16 type/generic.argument_count GEN-2",
            "m.hgl:18:35 type/generic.argument_count GEN-2",
            "m.hgl:19:32 type/generic.argument_count GEN-2",
        ]
    );
    let messages: Vec<&str> = checked
        .findings
        .iter()
        .map(|finding| finding.message.as_str())
        .collect();
    assert_eq!(
        messages,
        [
            "`Box` is a generic type and is given no arguments: it takes 1 argument",
            "`Box` takes 1 argument, and 2 are given",
            "`Pair` takes 2 arguments, and 1 is given",
            "`Quote` is not a generic type and takes no generic arguments",
            "`Side` is not a generic type and takes no generic arguments",
            "`Wide` takes from 2 to 3 arguments, and 1 is given",
            "`Wide` takes from 2 to 3 arguments, and 4 are given",
            "`T` is a generic parameter and takes no generic arguments",
            "`Base` is a generic type and is given no arguments: it takes 1 argument",
            "`Box` is a generic type and is given no arguments: it takes 1 argument",
            "`Box` takes 1 argument, and 2 are given",
        ]
    );
}

/// GEN-10: an argument that names a type pack passes on as many types
/// as the pack holds. The count is rejected when no length the pack may
/// have fits; a length that may fit is for the pass that resolves it.
#[test]
fn a_forwarded_pack_counts_for_what_it_may_hold() {
    let checked = module(concat!(
        "struct Row<...Ts{2}> { width: i64 }\n",
        "struct Box<T> { value: T }\n",
        "fn exact<...Us{2}>(row: Row<...Us>) {}\n",
        "fn with_one<T, ...Us{1}>(row: Row<T, ...Us>) {}\n",
        "fn single<...Us{1}>(boxed: Box<...Us>) {}\n",
        // Any number may be two.
        "fn open<...Us>(row: Row<...Us>) {}\n",
        "fn at_least<...Us{1:*}>(row: Row<...Us>) {}\n",
        // No length these may have is two, or one.
        "fn short<...Us{0:1}>(row: Row<...Us>) {}\n",
        "fn long<...Us{3:*}>(row: Row<...Us>) {}\n",
        "fn over<T, ...Us{2}>(row: Row<T, ...Us>) {}\n",
        "fn pair<...Us{2:3}>(boxed: Box<...Us>) {}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:9:27 type/generic.argument_count GEN-2",
            "m.hgl:10:26 type/generic.argument_count GEN-2",
            "m.hgl:11:27 type/generic.argument_count GEN-2",
            "m.hgl:12:28 type/generic.argument_count GEN-2",
        ]
    );
    let messages: Vec<&str> = checked
        .findings
        .iter()
        .map(|finding| finding.message.as_str())
        .collect();
    assert_eq!(
        messages,
        [
            "`Row` takes 2 arguments, and from 0 to 1 are given",
            "`Row` takes 2 arguments, and at least 3 are given",
            "`Row` takes 2 arguments, and 3 are given",
            "`Box` takes 1 argument, and from 2 to 3 are given",
        ]
    );
}

/// GEN-10: a cardinality is any integer literal. Forwarded packs whose
/// lengths sum past what a `u64` holds are counted without wrapping
/// round: the fewest stays more than any type takes, and the most is no
/// limit. GEN-10d, condition 4: three expansions of one pack give three
/// of each of its types, which is never the two `Row` takes.
#[test]
fn forwarded_packs_too_long_to_sum_are_still_counted() {
    let checked = module(concat!(
        "struct Row<...Ts{2}> { width: i64 }\n",
        "struct Any<...Ts> { width: i64 }\n",
        // Three times this is 2^64 + 2.
        "fn exact<...Us{6148914691236517206}>(row: Row<...Us, ...Us, ...Us>) {}\n",
        "fn at_most<...Us{0:6148914691236517206}>(row: Row<...Us, ...Us, ...Us>, rest: Any<...Us, ...Us, ...Us>) {}\n",
        "fn open<...Us{6148914691236517206}>(rest: Any<...Us, ...Us, ...Us>) {}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:4:43 type/generic.argument_count GEN-2",
            "m.hgl:5:47 type/generic.argument_count GEN-2"
        ]
    );
    assert_eq!(
        checked.findings[0].message,
        "`Row` takes 2 arguments, and more than can be counted are given"
    );
    assert_eq!(
        checked.findings[1].message,
        "`Row` takes 2 arguments, and 3 for each type of one pack are given"
    );
}

/// GEN-2a, GEN-10c.4, GEN-10d: only a struct whose only parameter is a pack
/// that admits none may be named bare; a flat written application checks every
/// pack against the `StructType::taken` split (first pack absorbs remainder,
/// each later pack takes 1), including ranged pack forwarding at declaration.
#[test]
fn a_struct_with_several_packs_is_counted_across_all_of_them() {
    let checked = module(concat!(
        "struct Columns<...As, ...Bs> { entry: i64 }\n",
        "struct RequiredFirst<...As{1}, ...Bs{0:1}> { entry: i64 }\n",
        "struct Capped<...As{0:1}, ...Bs{0:1}> { entry: i64 }\n",
        "struct NeedsTwo<...As, ...Bs{2}> { entry: i64 }\n",
        "const fn bare(x: Columns) -> i64 => x.entry\n",
        "const fn columns_one(x: Columns<i64>) -> i64 => x.entry\n",
        "const fn bare_required(x: RequiredFirst) -> i64 => x.entry\n",
        "const fn req_one(x: RequiredFirst<i64>) -> i64 => x.entry\n",
        "const fn req_two(x: RequiredFirst<i64, str>) -> i64 => x.entry\n",
        "const fn req_three(x: RequiredFirst<i64, str, bool>) -> i64 => x.entry\n",
        "const fn capped_one(x: Capped<i64>) -> i64 => x.entry\n",
        "const fn capped_two(x: Capped<i64, str>) -> i64 => x.entry\n",
        "const fn capped_three(x: Capped<i64, str, bool>) -> i64 => x.entry\n",
        "const fn ranged_over<...Us{3:4}>(x: Capped<...Us>) -> i64 => x.entry\n",
        "const fn flat_excluded(x: NeedsTwo<i64, str, bool>) -> i64 => x.entry\n",
        "const fn spread_excluded<...Us{2:3}>(x: NeedsTwo<...Us>) -> i64 => x.entry\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:6:18 type/generic.argument_count GEN-2",
            "m.hgl:8:27 type/generic.argument_count GEN-2",
            "m.hgl:9:21 type/generic.argument_count GEN-2",
            "m.hgl:11:23 type/generic.argument_count GEN-2",
            "m.hgl:14:26 type/generic.argument_count GEN-2",
            "m.hgl:15:37 type/generic.argument_count GEN-2",
            "m.hgl:16:27 type/generic.argument_count GEN-2",
            "m.hgl:17:41 type/generic.argument_count GEN-2",
        ],
        "{}",
        checked.report
    );
}

/// TYPE-3: "Generic applications are invariant by origin and complete
/// canonical arguments, a value argument by its value (UNIT-13)." Two
/// applications are one type when their arguments are the same: a
/// constant by its value, and one with no value known is the same as no
/// other.
#[test]
fn a_generic_application_is_known_by_its_arguments() {
    let checked = module(concat!(
        "struct Flag<const On: bool> { width: i64 }\n",
        "struct Label<const Text: str> { width: i64 }\n",
        "struct Sized<const N: i64> { width: i64 }\n",
        "fn flags(a: Flag<true>, b: Flag<false>, c: Flag<true>) {}\n",
        "fn labels(a: Label<\"bid\">, b: Label<\"ask\">, c: Label<\"bid\">) {}\n",
        // The spaces inside a string are part of it; those between
        // tokens are not.
        "fn spaced(a: Label<\"bid ask\">, b: Label<\"bid  ask\">, c: Label< \"bid ask\" >,\n",
        "    d: Sized<2*3>, e: Sized<2  *  3>, f: Sized<limit( 1 )>, g: Sized<limit(1)>) {}\n",
        "fn sizes(a: Sized<6>, b: Sized<2 * 3>, c: Sized<7>, d: Sized<limit()>, e: Sized<limit()>,\n",
        "    f: Sized<other()>) {}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:8:48 name/name.unknown UNIT-10",
            "m.hgl:8:70 name/name.unknown UNIT-10",
            "m.hgl:9:62 name/name.unknown UNIT-10",
            "m.hgl:9:81 name/name.unknown UNIT-10",
            "m.hgl:10:14 name/name.unknown UNIT-10",
        ]
    );
    let types = |name: &str| match detail(&checked, name) {
        Detail::Callable(signature) => signature
            .parameters
            .iter()
            .map(|parameter| parameter.ty.clone())
            .collect::<Vec<Type>>(),
        other => panic!("{name} is {other:?}"),
    };
    let flags = types("flags");
    assert_ne!(flags[0], flags[1]);
    assert_eq!(flags[0], flags[2]);
    let labels = types("labels");
    assert_ne!(labels[0], labels[1]);
    assert_eq!(labels[0], labels[2]);
    let spaced = types("spaced");
    assert_ne!(spaced[0], spaced[1]);
    assert_eq!(spaced[0], spaced[2]);
    assert_eq!(spaced[1].to_string(), "Label<\"bid  ask\">");
    assert_eq!(spaced[3], spaced[4]);
    // TYPE-18, FMT-5: a worked-out constant argument displays by its
    // canonical value, `6` here, whatever expression supplied it.
    assert_eq!(spaced[4].to_string(), "Sized<6>");
    // A constant is compared by its value alone
    // (`ConstantValue::same`); one with no value known, a call, shows
    // as written: it is the same as nothing, however alike two are
    // written.
    assert_eq!(spaced[5].to_string(), "Sized<limit( 1 )>");
    assert_ne!(spaced[5], spaced[6]);
    let sizes = types("sizes");
    assert_eq!(sizes[0], sizes[1]);
    assert_ne!(sizes[0], sizes[2]);
    assert_ne!(sizes[3], sizes[4]);
    assert_ne!(sizes[3], sizes[5]);
}

// ---- Ordinary value types ----

/// The grammar gives `value_type` to a set's element, a dictionary's
/// key, a window's value, an atomic payload and a result's payloads, and
/// `rolling_window`, `atomic` and `signal` are not value types. TYPE-12:
/// "An ordinary value type is written with no `rolling_window`,
/// `atomic`, or `signal` at any depth: `set<list<rolling_window<f64,
/// 5>>>` rejects." `ref` is no type at all, and the parser rejects it.
#[test]
fn a_part_that_is_a_value_is_an_ordinary_value_type() {
    let checked = module(concat!(
        "struct Quote { bid: f64 }\n",
        // What may hold an endpoint or a temporal shape.
        "fn good(a: list<atomic<Quote>>, b: dict<str, atomic<Quote>>, c: tuple<rolling_window<f64, 5>, atomic<Quote>>,\n",
        "    d: dict<str, rolling_window<f64, 5>>, e: list<atomic<Quote>>, f: delta<rolling_window<f64, 5>>,\n",
        "    g: set<tuple<i64, list<str>>>, h: atomic<dict<str, list<Quote>>>) {}\n",
        "fn sets(a: set<signal>, b: set<rolling_window<f64, 5>>, c: set<atomic<Quote>>) {}\n",
        "fn maps(a: dict<signal, f64>, b: dict<atomic<Quote>, f64>) {}\n",
        "fn windows(a: rolling_window<signal, 5>, b: rolling_window<rolling_window<f64, 5>, 5>) {}\n",
        "fn payloads(a: atomic<signal>, b: atomic<atomic<Quote>>) {}\n",
        "fn results(a: result<signal, error>, b: result<f64, rolling_window<f64, 5>>) {}\n",
        // A value is made of values, however deep.
        "fn deep(a: set<list<rolling_window<f64, 5>>>, b: atomic<dict<str, signal>>) {}\n",
        // And so through the arguments of a generic type.
        "struct Box<T> { value: T }\n",
        "fn boxed(a: atomic<Box<signal>>, b: set<Box<list<rolling_window<f64, 5>>>>, c: Box<atomic<Quote>>) {}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:6:16 type/type.not_ordinary TYPE-12",
            "m.hgl:6:32 type/type.not_ordinary TYPE-9",
            "m.hgl:6:64 type/type.not_ordinary TYPE-9",
            "m.hgl:7:17 type/type.not_ordinary TYPE-12",
            "m.hgl:7:39 type/type.not_ordinary TYPE-9",
            "m.hgl:8:30 type/type.not_ordinary TYPE-12",
            "m.hgl:8:60 type/type.not_ordinary TYPE-11",
            "m.hgl:9:23 type/type.not_ordinary TYPE-12",
            "m.hgl:9:42 type/type.not_ordinary TYPE-9",
            "m.hgl:10:22 type/type.not_ordinary TYPE-12",
            "m.hgl:10:53 type/type.not_ordinary TYPE-13",
            "m.hgl:11:21 type/type.not_ordinary TYPE-9",
            "m.hgl:11:67 type/type.not_ordinary TYPE-12",
            "m.hgl:13:24 type/type.not_ordinary TYPE-12",
            "m.hgl:13:41 type/type.not_ordinary TYPE-9",
        ]
    );
    assert_eq!(
        checked.findings[0].message,
        "`signal` is not an ordinary value type, and a set's element is one"
    );
    assert_eq!(
        checked.findings[6].message,
        "`rolling_window<f64, 5>` is not an ordinary value type, and a window's value is one"
    );
    assert_eq!(
        checked.findings[12].message,
        "`signal` is not an ordinary value type, and an atomic payload is one"
    );
}

/// The grammar gives `value_type` to a `const` parameter (FN-1), a
/// generic value parameter (GEN-13: "a value parameter of ordinary type
/// V") and the domain of an operator's properties (GEN-9). TYPE-12:
/// `signal` is no const value, and a `ref` parameter no `const` one: the
/// parser takes no `const` after the mark (FN-16). A value function's
/// parameters are ordinary values, with a default or without (FN-1).
#[test]
fn constant_configuration_is_an_ordinary_value_type() {
    let checked = module(concat!(
        "fn good(value: rolling_window<f64, 5>, const depth: i64, const names: list<str> = []) {}\n",
        "const fn defaults(value: f64, factor: f64 = 2.0, window: rolling_window<f64, 5> = []) -> f64 => 1.0\n",
        "fn constants(const a: atomic<list<f64>>, const b: signal, const c: atomic<i64>) {}\n",
        "fn generic<const N: signal>(value: f64) {}\n",
        "operator add<T>(left: T, right: T) -> T\n",
        "    properties<i64, rolling_window<i64, 5>> { associative }\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:3:58 type/type.not_ordinary FN-1",
            "m.hgl:4:23 type/type.not_ordinary FN-1",
            "m.hgl:4:51 type/type.not_ordinary TYPE-12",
            "m.hgl:4:68 type/type.not_ordinary FN-1",
            "m.hgl:5:21 type/type.not_ordinary TYPE-12",
            "m.hgl:7:21 type/type.not_ordinary GEN-9",
        ]
    );
    assert_eq!(
        checked.findings[0].message,
        "`rolling_window<f64, 5>` is not an ordinary value type, and a parameter of a value function is \
         one"
    );
    assert_eq!(
        checked.findings[4].message,
        "`signal` is not an ordinary value type, and a generic value parameter is one"
    );
}

// ---- Endpoints ----

/// TYPE-12: "`signal` is a complete temporal input constraint with no
/// readable payload; it is not a result, nested shape, field, or const
/// value."
#[test]
fn signal_is_the_whole_type_of_an_input() {
    let checked = module(concat!(
        "fn good(tick: signal, value: f64) -> f64 => value\n",
        "native fn pulse(tick: signal)\n",
        "fn output() -> signal { when {} }\n",
        "struct Field { tick: signal }\n",
        "fn nested(a: list<signal>, b: list<list<signal>>, c: tuple<i64, signal>, d: dict<str, signal>) {}\n",
        // FN-8: each argument a positional pack captures is an input.
        "fn packed(ticks: ...signal) {}\n",
        // Neither a local nor an anonymous function's parameter is an
        // input of a function.
        "fn body(value: f64) -> f64 {\n    let tick: signal = make()\n    let each = fn(x: signal) => 1\n    return value\n}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:4:16 type/signal.position TYPE-12",
            "m.hgl:5:22 type/signal.position TYPE-12",
            "m.hgl:6:19 type/signal.position TYPE-12",
            "m.hgl:6:41 type/signal.position TYPE-12",
            "m.hgl:6:65 type/signal.position TYPE-12",
            "m.hgl:6:87 type/signal.position TYPE-12",
            "m.hgl:9:15 type/signal.position TYPE-12",
            "m.hgl:9:24 name/name.unknown UNIT-10",
            "m.hgl:10:16 type/function.value FN-17",
            "m.hgl:10:22 type/signal.position TYPE-12",
        ]
    );
    assert_eq!(
        checked.findings[0].message,
        "`signal` is the whole type of an input, and nothing else"
    );
}

/// TYPE-14: "`T?` denotes an ordinary value that is either a T or null,
/// where T is an admitted ordinary value type ... Where T is no ordinary
/// value type ... `T?` is admitted only as the whole type of a
/// function's temporal parameter, whose argument may be omitted
/// (UNIT-8), or of a struct field, which is then optional (TYPE-4). It
/// is no result type, local's annotation, or part of another type."
#[test]
fn a_nullable_type_is_an_ordinary_value_or_null() {
    let checked = module(concat!(
        "const fn good(b: list<f64?>, a: f64?, c: list<f64>?, d: dict<str, f64?>?) -> f64? => a\n",
        // On the whole type of an input `?` follows any type: the
        // argument may be omitted.
        "fn inputs(a: f64?, b: signal?, c: rolling_window<f64, 5>?, d: atomic<i64>?, e: list<rolling_window<f64, 5>>?) {}\n",
        // Not in a result, a local's annotation, a part of another
        // type, a value function's parameter or a `const` one.
        "fn output() -> signal? { when {} }\n",
        "fn body() {\n    let window: rolling_window<f64, 5>? = make()\n}\n",
        "fn parts(a: list<signal?>, b: dict<str, rolling_window<f64, 5>?>) {}\n",
        "const fn values(a: rolling_window<f64, 5>?) -> i64 => 1\n",
        "fn configured(const a: signal?) {}\n",
        // As what a set's element must be, and as a key that takes no
        // `?`.
        "fn once(a: set<signal?>) {}\n",
        // On the whole type of a field it makes the field optional; a
        // `signal` is no field with it or without.
        "struct Fields {\n    last: atomic<i64>?\n    window: rolling_window<f64, 5>?\n    tick: signal?\n}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:4:16 type/type.not_ordinary TYPE-14",
            "m.hgl:6:17 type/type.not_ordinary TYPE-14",
            "m.hgl:6:43 name/name.unknown UNIT-10",
            "m.hgl:8:18 type/type.not_ordinary TYPE-14",
            "m.hgl:8:41 type/type.not_ordinary TYPE-14",
            "m.hgl:9:20 type/type.not_ordinary FN-1",
            "m.hgl:10:24 type/type.not_ordinary TYPE-12",
            "m.hgl:11:16 type/nullable.key TYPE-14",
            "m.hgl:11:16 type/type.not_ordinary TYPE-12",
            "m.hgl:15:11 type/signal.position TYPE-12",
        ]
    );
    assert_eq!(
        checked.findings[0].message,
        "`signal` is not an ordinary value type, and what `?` is applied to is one"
    );
    assert_eq!(
        checked.findings[5].message,
        "`rolling_window<f64, 5>` is not an ordinary value type, and a parameter of a value function is one"
    );
    assert_eq!(
        signature(&checked, "inputs"),
        // TYPE-9: `atomic<i64>` is `i64`.
        "(a: f64?, b: signal?, c: rolling_window<f64, 5>?, d: i64?, e: list<rolling_window<f64, 5>>?)"
    );
    // TYPE-15: "`list<f64?>` has nullable elements; `list<f64>?` is a
    // nullable list value." They are two types.
    assert_eq!(
        signature(&checked, "good"),
        "(b: list<f64?>, a: f64?, c: list<f64>?, d: dict<str, f64?>?) -> f64?"
    );
}

/// TYPE-14: "A set's element and a dictionary's key are never null and
/// take no `?`" (owner's decision of 2026-11-15 on hgl_spec issue 21,
/// item 14).
#[test]
fn a_key_is_never_null() {
    let checked = module(concat!(
        "fn good(a: set<str>, b: dict<str, f64?>, c: list<str?>, d: dict<str, set<i64>>?) {}\n",
        "fn maps(a: set<str?>, b: dict<str?, f64>, c: list<set<i64?>>, d: dict<tuple<i64, str>?, f64>) {}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:3:16 type/nullable.key TYPE-14",
            "m.hgl:3:31 type/nullable.key TYPE-14",
            "m.hgl:3:55 type/nullable.key TYPE-14",
            "m.hgl:3:71 type/nullable.key TYPE-14",
        ]
    );
    assert_eq!(
        checked.findings[0].message,
        "a set's element is never null and takes no `?`"
    );
    assert_eq!(
        checked.findings[1].message,
        "a dictionary's key is never null and takes no `?`"
    );
}

/// GEN-10: "`{n:m}` ... inclusive bounded arity, with m at least n"
/// (owner's decision of 2026-11-15 on hgl_spec issue 21, item 15).
#[test]
fn a_cardinalitys_upper_bound_is_at_least_its_lower() {
    let checked = module(concat!(
        "fn good<...Ts{2:2}, ...Ks>(rest: ...Ts, named: ...{Ks}{0:3}) {}\n",
        "fn generic<...Ts{3:2}>(rest: ...Ts) {}\n",
        "fn positional(rest: ...f64{2:1}) {}\n",
        "struct Row<T, ...Ts{5:0}> { first: T }\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:3:20 type/pack.cardinality GEN-10",
            "m.hgl:4:30 type/pack.cardinality GEN-10",
            "m.hgl:5:23 type/pack.cardinality GEN-10",
        ]
    );
    assert_eq!(
        checked.findings[0].message,
        "a pack holds from 3 to 2: the upper bound is below the lower"
    );
}

// ---- Sizes ----

/// TYPE-10: a fixed list keeps its type outside an unsized value parameter.
#[test]
fn a_fixed_lists_size_remains_part_of_its_type() {
    let checked = module(concat!(
        "struct Holder { items: list<i64> }\n",
        "const fn first_of(items: list<i64>) -> i64 => items[0]\n",
        "const fn return_list(items: list<i64, 2>) -> list<i64> => items\n",
        "const fn bind_list(items: list<i64, 2>) { let copy: list<i64> = items }\n",
        "const fn hold_list(items: list<i64, 2>) -> Holder => Holder(items: items)\n",
        "const fn wrong_element(items: list<bool, 2>) -> i64 => first_of(items)\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:4:59 type/type.mismatch EXPR-5",
            "m.hgl:5:65 type/type.mismatch EXPR-5",
            "m.hgl:6:68 type/type.mismatch EXPR-5",
            "m.hgl:7:65 type/type.mismatch EXPR-5",
        ],
        "{}",
        checked.report
    );
}

/// TYPE-10: diagnostics name both growing-list spellings `list<T>`.
#[test]
fn growing_list_spellings_have_one_diagnostic_type_name() {
    let checked = module(concat!(
        "const fn plain(value: bool) -> list<i64> => value\n",
        "const fn explicit(value: bool) -> list<i64, unbounded> => value\n",
    ));
    let [plain, explicit] = checked.findings.as_slice() else {
        panic!("{}", checked.report);
    };
    assert_eq!(plain.code, "type/type.mismatch");
    assert_eq!(explicit.code, plain.code);
    assert_eq!(explicit.message, plain.message);
    assert!(plain.message.contains("`list<i64>`"), "{}", plain.message);
}

/// TYPE-10: "`list<T>` denotes a growing shape; fixed sizes are
/// nonnegative constants. `unbounded` is the size sentinel. Size
/// participates in identity ... A tuple retains positional identity and
/// is not a fixed list alias."
#[test]
fn a_lists_size_is_a_nonnegative_count() {
    let checked = module(concat!(
        "fn good<const N: i64, M>(a: list<f64>, b: list<f64, 3>, c: list<f64, unbounded>,\n",
        "    d: list<f64, N>, e: list<f64, M>, f: list<f64, 0>, g: list<f64, 2 * 3>,\n",
        "    h: list<f64, (1 + 2)>, i: list<f64, 0x10>, j: list<f64, N + 1>, k: tuple<f64, f64>) {}\n",
        "fn negative(a: list<f64, -1>, b: list<f64, 2 - 3>) {}\n",
        "fn kinds(a: list<f64, 5m>, b: list<f64, 1.5>, c: list<f64, \"three\">, d: list<f64, true>) {}\n",
        "fn typed<const D: duration, const F: f64>(a: list<f64, D>, b: list<f64, F>) {}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:5:26 type/list.size TYPE-10",
            "m.hgl:5:44 type/list.size TYPE-10",
            "m.hgl:6:23 type/list.size TYPE-10",
            "m.hgl:6:41 type/list.size TYPE-10",
            "m.hgl:6:60 type/list.size TYPE-10",
            "m.hgl:6:83 type/list.size TYPE-10",
            "m.hgl:7:56 type/list.size TYPE-10",
            "m.hgl:7:73 type/list.size TYPE-10",
        ]
    );
    let messages: Vec<&str> = checked
        .findings
        .iter()
        .map(|finding| finding.message.as_str())
        .collect();
    assert_eq!(
        messages,
        [
            "a list's size is not negative",
            "a list's size is not negative",
            "a list's size is a count, and this is a duration",
            "a list's size is a count, and this is a float",
            "a list's size is a count, and this is a string",
            "a list's size is a count, and this is a bool",
            "a list's size is a count, and `D` is a constant of type `duration`",
            "a list's size is a count, and `F` is a constant of type `f64`",
        ]
    );

    // Size is part of what the type is, by its value and not its
    // spelling.
    let Detail::Callable(good) = detail(&checked, "good") else {
        panic!("good is a function");
    };
    let ty = |name: &str| {
        &good
            .parameters
            .iter()
            .find(|parameter| parameter.name == name)
            .expect("the parameter exists")
            .ty
    };
    assert_ne!(ty("a"), ty("b"));
    assert_eq!(ty("a"), ty("c"));
    assert_eq!(ty("c").to_string(), "list<f64>");
    assert_ne!(ty("b"), ty("c"));
    assert_ne!(ty("b"), ty("f"));
    assert_eq!(ty("b"), ty("h"));
    assert_ne!(ty("d"), ty("e"));
    // TYPE-18, FMT-5: a size with a known value displays it
    // canonically, `6` and `16`, whatever expression supplied it; one
    // naming a generic parameter has no value and shows as written.
    assert_eq!(ty("g").to_string(), "list<f64, 6>");
    assert_eq!(ty("h").to_string(), "list<f64, 3>");
    assert_eq!(ty("i").to_string(), "list<f64, 16>");
    assert_eq!(ty("j").to_string(), "list<f64, N + 1>");
    // A tuple of two is not a list of two.
    assert_ne!(ty("k").to_string(), "list<f64, 2>");
}

/// GEN-1: "Generic scope covers the whole declaration." A size that
/// names a generic value parameter is checked against that parameter's
/// type wherever the parameter is declared, before the use or after.
#[test]
fn a_size_is_checked_against_a_parameter_declared_after_it() {
    let checked = module(concat!(
        "fn good<const N: list<i64, C>, const C: i64>(value: f64) {}\n",
        "fn later<const N: list<i64, D>, const D: duration>(value: f64) {}\n",
        "fn earlier<const D: duration, const N: list<i64, D>>(value: f64) {}\n",
    ));
    // Each once: reading a type to learn it reports nothing.
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:3:29 type/list.size TYPE-10",
            "m.hgl:4:50 type/list.size TYPE-10",
        ]
    );
    assert_eq!(
        signature(&checked, "later"),
        "<const N: list<i64, D>, const D: duration>(value: f64)"
    );
    // And each written type is recorded once.
    assert_eq!(
        written(&checked),
        [
            "list<i64, C>",
            "i64",
            "f64",
            "list<i64, D>",
            "duration",
            "f64",
            "duration",
            "list<i64, D>",
            "f64",
        ]
    );
}

/// TYPE-11: "Its maximum and minimum have one constant kind: tick count
/// or duration ... Omitted minimum equals maximum".
#[test]
fn a_windows_sizes_are_of_one_kind() {
    let checked = module(concat!(
        "fn good<const N: i64, const D: duration, M>(a: rolling_window<f64, 5>, b: rolling_window<f64, 5m>,\n",
        "    c: rolling_window<f64, 5, 2>, d: rolling_window<f64, 5m, 30s>, e: rolling_window<f64, N>,\n",
        "    f: rolling_window<f64, D, 1s>, g: rolling_window<f64, M, 2>, h: rolling_window<f64, N, 1>) {}\n",
        // The specification's illustration, then the other way round.
        "fn invalid(value: rolling_window<f64, 5m, 3>) { when {} }\n",
        "fn mixed(a: rolling_window<f64, 5, 1s>, b: rolling_window<f64, N, 1s>) {}\n",
        "fn mixed_generic<const N: i64, const D: duration>(a: rolling_window<f64, N, 1s>, b: rolling_window<f64, D, 1>) {}\n",
        // Neither a tick count nor a duration.
        "fn wrong(a: rolling_window<f64, 1.5>, b: rolling_window<f64, \"long\">, c: rolling_window<f64, 5, null>) {}\n",
        "fn wrong_generic<const F: f64>(a: rolling_window<f64, F>) {}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:5:43 type/rolling_window.size_kind TYPE-11",
            "m.hgl:6:36 type/rolling_window.size_kind TYPE-11",
            "m.hgl:6:64 name/name.unknown UNIT-10",
            "m.hgl:7:77 type/rolling_window.size_kind TYPE-11",
            "m.hgl:7:108 type/rolling_window.size_kind TYPE-11",
            "m.hgl:8:33 type/rolling_window.size_kind TYPE-11",
            "m.hgl:8:62 type/rolling_window.size_kind TYPE-11",
            "m.hgl:8:97 type/rolling_window.size_kind TYPE-11",
            "m.hgl:9:55 type/rolling_window.size_kind TYPE-11",
        ]
    );
    assert_eq!(
        checked.findings[0].message,
        "a window's sizes are of one kind: the maximum is a duration and the minimum is a tick \
         count"
    );
    assert_eq!(
        checked.findings[5].message,
        "a window's size is a tick count or a duration, and this is a float"
    );
    assert_eq!(
        checked.findings[8].message,
        "a window's size is a tick count or a duration, and `F` is a constant of type `f64`"
    );
    // UNIT-10: nothing binds `N` in `mixed`, so its kind is not known,
    // and it is reported as that and as nothing more.
    assert_eq!(checked.prelude_names("m"), ["N"]);
}

/// TYPE-11: "Omitted minimum equals maximum ... Size/kind are part of
/// identity." A window whose minimum is written as its maximum is the
/// window with no minimum written.
#[test]
fn an_omitted_minimum_is_the_maximum() {
    let checked = module(concat!(
        "fn windows<const N: i64>(a: rolling_window<i64, 5>, b: rolling_window<i64, 5, 5>, c: rolling_window<i64, 5, 2>,\n",
        "    d: rolling_window<f64, 5m>, e: rolling_window<f64, 5m, 300s>, f: rolling_window<f64, N>, g: rolling_window<f64, N, N>,\n",
        "    h: rolling_window<i64, 2 + 3, 5>) {}\n",
    ));
    assert_eq!(checked.summary(), NONE);
    let Detail::Callable(windows) = detail(&checked, "windows") else {
        panic!("windows is a function");
    };
    let ty = |name: &str| {
        &windows
            .parameters
            .iter()
            .find(|parameter| parameter.name == name)
            .expect("the parameter exists")
            .ty
    };
    assert_eq!(ty("a"), ty("b"));
    assert_eq!(ty("b").to_string(), "rolling_window<i64, 5>");
    assert_ne!(ty("a"), ty("c"));
    assert_eq!(ty("d"), ty("e"));
    assert_eq!(ty("f"), ty("g"));
    assert_eq!(ty("a"), ty("h"));
}

/// TYPE-11: "Tick sizes are positive; duration maximum is positive and
/// minimum may be zero. Minimum cannot exceed maximum."
#[test]
fn a_windows_sizes_are_in_bounds() {
    let checked = module(concat!(
        "fn good(a: rolling_window<f64, 1>, b: rolling_window<f64, 5, 5>, c: rolling_window<f64, 1us>,\n",
        "    d: rolling_window<f64, 5m, 0s>, e: rolling_window<f64, 5m, 5m>, f: rolling_window<f64, 2 * 3, 6>) {}\n",
        "fn ticks(a: rolling_window<f64, 0>, b: rolling_window<f64, -5>, c: rolling_window<f64, 5, 0>, d: rolling_window<f64, 5, 6>) {}\n",
        "fn durations(a: rolling_window<f64, 0s>, b: rolling_window<f64, -5m>, c: rolling_window<f64, 5m, -1s>,\n",
        "    d: rolling_window<f64, 5m, 10m>, e: rolling_window<f64, 1h, 61m>) {}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:4:33 type/rolling_window.size_bounds TYPE-11",
            "m.hgl:4:60 type/rolling_window.size_bounds TYPE-11",
            "m.hgl:4:91 type/rolling_window.size_bounds TYPE-11",
            "m.hgl:4:121 type/rolling_window.size_bounds TYPE-11",
            "m.hgl:5:37 type/rolling_window.size_bounds TYPE-11",
            "m.hgl:5:65 type/rolling_window.size_bounds TYPE-11",
            "m.hgl:5:98 type/rolling_window.size_bounds TYPE-11",
            "m.hgl:6:32 type/rolling_window.size_bounds TYPE-11",
            "m.hgl:6:65 type/rolling_window.size_bounds TYPE-11",
        ]
    );
    let messages: Vec<&str> = checked
        .findings
        .iter()
        .map(|finding| finding.message.as_str())
        .collect();
    assert_eq!(
        messages,
        [
            "a window holds at least one tick",
            "a window holds at least one tick",
            "a window's minimum is at least one tick",
            "a window's minimum cannot exceed its maximum",
            "a window's duration is more than zero",
            "a window's duration is more than zero",
            "a window's minimum duration is not negative",
            "a window's minimum cannot exceed its maximum",
            "a window's minimum cannot exceed its maximum",
        ]
    );
}

/// LEX-7: "Minus is an operator, not part of a numeric literal ... the
/// full signed minimum" is a minus before 2^63, which is a constant like
/// any other.
#[test]
fn a_minus_before_two_to_the_sixty_third_is_the_least_integer() {
    let checked = module(concat!(
        "fn least(a: list<f64, -9223372036854775808>, b: list<f64, -9223372036854775807 - 1>) {}\n",
        // What overflows is no size (ERR-9). 2^63 with no minus directly
        // before it is no `i64`, and is rejected as a literal.
        "fn left(a: list<f64, 9223372036854775807 + 1>, b: list<f64, -(9223372036854775808)>) {}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:2:23 type/list.size TYPE-10",
            "m.hgl:2:59 type/list.size TYPE-10",
            "m.hgl:3:22 type/constant.failure TYPE-10",
            "m.hgl:3:63 parse/number.integer_range LEX-7",
        ]
    );
}

// ---- Defaults ----

/// UNIT-8, by the owner's decision of 2026-11-15 on hgl_spec issue 21,
/// item 16: any parameter but a pack may have a default, a temporal
/// input included, which is then wired as a constant of it. The type of
/// such an input is a temporal type like any other.
#[test]
fn any_parameter_but_a_pack_may_have_a_default() {
    let checked = module(concat!(
        "const fn value(first: f64, second: f64 = 2.0) -> f64 => first\n",
        "fn configured(first: f64, const second: f64 = 2.0) -> f64 => first\n",
        "native const fn native_value(first: f64 = 1.0) -> f64\n",
        // UNIT-8, TYPE-11: the constant publishes one arrival.
        "fn temporal(first: f64, second: f64 = 2.0, window: rolling_window<f64, 5> = 1.0) -> f64 => first\n",
        "native fn native_temporal(first: f64 = 1.0) -> f64\n",
        "native fn completed(first: f64) -> f64\n",
        "native fn completed(first: f64 = 1.0) -> f64 { when; }\n",
        "operator scale(left: f64, right: f64 = 2.0) -> f64\n",
        "impl fn scale(left: f64, right: f64 = 3.0) -> f64 => left\n",
        // FN-8: a pack has none.
        "fn packed(rest: ...f64 = 1.0) {}\n",
    ));
    assert_eq!(checked.summary(), ["m.hgl:11:24 type/pack.default FN-8"]);
    assert_eq!(
        signature(&checked, "temporal"),
        "(first: f64, second: f64 = ..., window: rolling_window<f64, 5> = ...) -> f64"
    );
}

// ---- Value functions ----

/// FN-1: a `const fn` "computes ordinary values for one invocation": its
/// parameter and result types are ordinary value types (owner's decision
/// of 2026-11-15 on hgl_spec issue 21, item 12).
#[test]
fn a_value_functions_signature_is_of_ordinary_values() {
    let checked = module(concat!(
        "const fn good(a: list<f64?>, b: dict<str, f64>, c: tuple<i64, str>?, rest: ...f64) -> set<str> => {,}\n",
        "const fn parameters(a: atomic<list<f64>>, b: signal, c: rolling_window<f64, 5>, d: atomic<i64>) -> i64 => 1\n",
        "const fn nested(a: list<signal>, rest: ...atomic<list<f64>>) -> i64 => 1\n",
        "const fn gives() -> signal => make()\n",
        "native const fn native_value(a: rolling_window<f64, 5>) -> atomic<i64>\n",
        // A temporal function takes and gives them all.
        "fn temporal(ref a: f64, b: signal, c: rolling_window<f64, 5>, d: atomic<i64>) -> ref f64 {\n    when { return a }\n}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:3:24 type/type.not_ordinary FN-1",
            "m.hgl:3:46 type/type.not_ordinary TYPE-12",
            "m.hgl:3:57 type/type.not_ordinary FN-1",
            "m.hgl:3:84 type/type.not_ordinary FN-1",
            "m.hgl:4:25 type/type.not_ordinary TYPE-12",
            "m.hgl:4:43 type/type.not_ordinary FN-1",
            "m.hgl:5:21 type/type.not_ordinary TYPE-12",
            "m.hgl:5:31 name/name.unknown UNIT-10",
            "m.hgl:6:33 type/type.not_ordinary FN-1",
            "m.hgl:6:60 type/type.not_ordinary FN-1",
        ]
    );
    assert_eq!(
        checked.findings[2].message,
        "`rolling_window<f64, 5>` is not an ordinary value type, and a parameter of a value function is \
         one"
    );
    assert_eq!(
        checked.findings[6].message,
        "`signal` is not an ordinary value type, and the result of a value function is one"
    );
}

// ---- A parameter in a constraint ----

/// GEN-3: a `requires` says what must hold of "a declaration's generic
/// parameters". An ordinary parameter marked `const` is fixed only when
/// the graph is built (FN-1), so one that names it rejects where it is
/// written, of a candidate as of any function: "An option that selects
/// among candidates is a generic value parameter" (GEN-6e). The report
/// says how to write it, and a call adds none of its own (ERR-9).
#[test]
fn a_const_parameter_in_a_constraint_is_rejected() {
    let checked = module(concat!(
        "export enum Zero { ieee, nan, error }\n",
        "operator ratio<L, R, O>(lhs: L, rhs: R, const zero: Zero = .ieee) -> O\n",
        "native impl fn ratio(lhs: f64, rhs: f64, const zero: Zero) -> f64\n",
        "    requires zero in {.ieee, .nan}\n",
        "native impl const fn ratio(lhs: i64, rhs: i64, const zero: Zero) -> f64\n",
        "    requires zero == .error\n",
        // The constant may stand on either side of `==`.
        "impl const fn ratio(lhs: bool, rhs: bool, const zero: Zero) -> bool requires .nan == zero => lhs\n",
        // An option of the candidate's own, marked or not.
        "operator halved<T>(value: T) -> T\n",
        "impl const fn halved(value: f64, zero: Zero = .ieee) -> f64 requires zero == .ieee => value\n",
        // Functions that are no candidates, and a constant by its name.
        "const Z: Zero = .ieee\n",
        "fn scaled(value: f64, const mode: Zero) -> f64 requires mode == Z => value\n",
        "const fn f(const y: i64) -> i64 requires y == 1 => y\n",
        "const fn g(const y: i64) -> i64 requires y + 1 == 2 => y\n",
        "const fn calls() -> i64 => f(1) + f(2) + g(1) + g(2)\n",
        "fn graph(value: f64) -> f64 => scaled(value, .nan)\n",
        // The two ways the report gives.
        "const fn generic<const y: i64>() -> i64 requires y == 1 => y\n",
        "const fn checked(const y: i64) -> i64 expect y == 1 raises \"numeric.out_of_range\" => y\n",
        "const fn ways() -> i64 => generic(y: 1) + checked(1)\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:5:14 type/type.not_a_type UNIT-10",
            "m.hgl:7:14 type/type.not_a_type UNIT-10",
            "m.hgl:8:86 type/type.not_a_type UNIT-10",
            "m.hgl:10:70 type/type.not_a_type UNIT-10",
            "m.hgl:12:57 type/type.not_a_type UNIT-10",
            "m.hgl:13:42 type/type.not_a_type UNIT-10",
            "m.hgl:14:42 type/type.not_a_type GEN-3",
        ],
        "{}",
        checked.report
    );
    let told = checked
        .report
        .matches("to test `y`, declare it as a generic value parameter, `<const y: ...>`, or check it in the body")
        .count();
    assert_eq!(told, 2, "{}", checked.report);
}

/// ERR-9: a call of a candidate whose `requires` is rejected where it is
/// written does not report the same condition again as one not judged.
#[test]
fn a_candidates_rejected_constraint_is_not_reported_at_its_calls() {
    let checked = module(concat!(
        "const F: str = format(\"{}\", 1)\n",
        "operator near(x: i64, const w: str = \"v\") -> i64\n",
        "impl const fn near(x: i64, const w: str = \"v\") -> i64 requires w == F => 2\n",
        "const fn a() -> i64 => near(1)\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:4:64 type/type.not_a_type UNIT-10"],
        "{}",
        checked.report
    );
}

/// GEN-3: "`requires` ... cannot inspect temporal values", nor any other
/// parameter: a temporal input, a parameter of a value function, and an
/// option, wherever it stands and whatever it is compared with, are each
/// read as the type they are not.
#[test]
fn another_parameter_in_a_constraint_is_rejected() {
    let checked = module(concat!(
        "export enum Zero { ieee, nan, error }\n",
        "operator ratio<L, R, O>(lhs: L, rhs: R, const zero: Zero = .ieee) -> O\n",
        "operator plain<T>(value: T, mode: Zero) -> T\n",
        // A temporal input: the specification's deliberate rejection.
        "native impl fn ratio(lhs: f64, rhs: f64, const zero: Zero) -> f64\n",
        "    requires rhs == 0.0\n",
        // A parameter of a value candidate that is no option.
        "native impl const fn ratio(lhs: i64, rhs: i64, zero: Zero) -> f64\n",
        "    requires lhs == 0\n",
        // A value function that is no candidate.
        "const fn unmarked(value: f64, mode: Zero) -> f64 requires mode == .ieee => value\n",
        // A candidate whose operator does not mark the parameter.
        "impl const fn plain(value: i64, mode: Zero) -> i64 requires mode == .nan => value\n",
        // `is` compares types, and a set holds the constants.
        "native impl const fn ratio(lhs: str, rhs: str, zero: Zero) -> f64\n",
        "    requires zero is Zero\n",
        "native impl const fn ratio(lhs: bool, rhs: bool, zero: Zero) -> f64\n",
        "    requires .ieee in {zero}\n",
        // What an option is compared with is constants, not types.
        "native impl const fn ratio(lhs: date, rhs: date, zero: Zero) -> f64\n",
        "    requires zero == i64\n",
        "native impl const fn ratio(lhs: time, rhs: time, zero: Zero) -> f64\n",
        "    requires zero in {i64, f64}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:6:14 type/type.not_a_type UNIT-10",
            "m.hgl:8:14 type/type.not_a_type UNIT-10",
            "m.hgl:9:59 type/type.not_a_type UNIT-10",
            "m.hgl:10:61 type/type.not_a_type UNIT-10",
            "m.hgl:12:14 type/type.not_a_type UNIT-10",
            "m.hgl:14:24 type/type.not_a_type UNIT-10",
            "m.hgl:16:14 type/type.not_a_type UNIT-10",
            "m.hgl:18:14 type/type.not_a_type UNIT-10",
        ]
    );
    assert_eq!(
        checked.findings[0].message,
        "`rhs` is a parameter, not a type"
    );
    // Each says what a constraint may name.
    let noted = checked
        .report
        .matches("a `requires` reads generic parameters and constants")
        .count();
    assert_eq!(noted, checked.findings.len(), "{}", checked.report);
}

// ---- What is not known ----

/// ERR-9: "Do not demand cascaded diagnostics after an earlier error
/// prevents checking." A type that is not known is reported once, where
/// it is wrong, and what holds it is still checked.
#[test]
fn an_unknown_type_is_reported_once_and_its_surroundings_are_checked() {
    let checked = module(concat!(
        "const fn helper() -> i64 => 1\n",
        "fn f(a: set<helper>, b: rolling_window<helper, 5m, 3>, c: list<Missing, -1>) {}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:3:13 type/type.not_a_type UNIT-10",
            "m.hgl:3:40 type/type.not_a_type UNIT-10",
            "m.hgl:3:52 type/rolling_window.size_kind TYPE-11",
            "m.hgl:3:64 name/name.unknown UNIT-10",
            "m.hgl:3:73 type/list.size TYPE-10",
        ]
    );
    assert_eq!(
        signature(&checked, "f"),
        "(a: set<_>, b: rolling_window<_, 5m, 3>, c: list<_, -1>)"
    );
}

/// TYPE-1: "An `f64` is no set element and no dictionary key, and nor is a
/// type that holds one at any depth: a `T?`, a tuple, a list, a set or a
/// dictionary with an element, a position, a key or a value of such a
/// type, or a struct with a field of such a type, the fields it has from
/// its parents included, a generic one with its arguments in place ...
/// reject (`key.unstable`)."
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn unstable_float_keys_and_set_elements_are_rejected() {
    let plain = module(concat!(
        "const items: set<f64> = {1.0,}\n",
        "const numbers: dict<f64, i64> = {1.0: 7}\n",
        "const ok_items: set<i64> = {1,}\n",
        "const ok_numbers: dict<i64, i64> = {1: 7}\n",
        "const ok_values: dict<str, f64> = {\"x\": 1.0}\n",
    ));
    assert_eq!(
        plain.summary(),
        [
            "m.hgl:2:18 type/key.unstable TYPE-1",
            "m.hgl:3:21 type/key.unstable TYPE-1",
        ]
    );

    let key_types = module(concat!(
        "struct Quote { price: f64 }\n",
        "const direct: set<f64> = {1.0,}\n",
        "const nested: dict<tuple<str, f64>, i64> = {(\"x\", 1.0): 3}\n",
        "const structured: set<Quote> = {Quote(price: 1.0),}\n",
        "const signed_zero: dict<f64, i64> = {0.0: 1}\n",
        "const fn read_signed_zero() -> i64 => signed_zero[0.0]\n",
        "const fn read_ok_int(d: dict<i64, i64>) -> i64 => d[0]\n",
        "const fn read_ok_str(d: dict<str, i64>) -> i64 => d[\"a\"]\n",
    ));
    assert_eq!(
        key_types.summary(),
        [
            "m.hgl:3:19 type/key.unstable TYPE-1",
            "m.hgl:4:20 type/key.unstable TYPE-1",
            "m.hgl:5:23 type/key.unstable TYPE-1",
            "m.hgl:6:25 type/key.unstable TYPE-1",
        ]
    );

    let deep_and_inherited = module(concat!(
        "abstract struct Base { price: f64 }\n",
        "struct Sub : Base { id: i64 }\n",
        "struct SafeCyclic { next: SafeCyclic? = null\n id: i64 }\n",
        "struct FloatCyclic { next: FloatCyclic? = null\n price: f64 }\n",
        "struct Inner { cost: f64 }\n",
        "struct Outer { inner: Inner }\n",
        "struct Box<T> { value: T }\n",
        "fn bad(\n",
        "    a: set<list<f64>>,\n",
        "    b: dict<list<tuple<str, f64?>>, i64>,\n",
        "    c: set<dict<str, f64>>,\n",
        "    d: dict<result<f64, error>, i64>,\n",
        "    e: set<delta<Inner>>,\n",
        "    f: set<set<f64>>,\n",
        "    g: set<Sub>,\n",
        "    h: dict<Outer, i64>,\n",
        "    i: set<FloatCyclic>,\n",
        "    j: set<Box<f64>>,\n",
        "    k: set<f64?>,\n",
        "    l: set<result<i64, f64>>,\n",
        ") {}\n",
        "fn good(\n",
        "    a: dict<str, f64>,\n",
        "    b: dict<i64, tuple<str, Inner>>,\n",
        "    c: set<SafeCyclic>,\n",
        "    d: set<Box<i64>>,\n",
        "    e: set<delta<set<i64>>>,\n",
        "    f: set<any>,\n",
        "    g: dict<any, i64>,\n",
        ") {}\n",
    ));
    assert_eq!(
        deep_and_inherited.summary(),
        [
            "m.hgl:12:12 type/key.unstable TYPE-1",
            "m.hgl:13:13 type/key.unstable TYPE-1",
            "m.hgl:14:12 type/key.unstable TYPE-1",
            "m.hgl:15:13 type/key.unstable TYPE-1",
            "m.hgl:16:12 type/key.unstable TYPE-1",
            "m.hgl:17:16 type/key.unstable TYPE-1",
            "m.hgl:18:12 type/key.unstable TYPE-1",
            "m.hgl:19:13 type/key.unstable TYPE-1",
            "m.hgl:20:12 type/key.unstable TYPE-1",
            "m.hgl:21:12 type/key.unstable TYPE-1",
            "m.hgl:22:12 type/nullable.key TYPE-14",
            "m.hgl:22:12 type/key.unstable TYPE-1",
            "m.hgl:23:12 type/key.unstable TYPE-1",
        ]
    );
}

/// TYPE-1, TYPE-16a,c: a struct delta stores a window's arrival or an
/// atomic field's whole payload, including a selected pack member (#3421).
#[test]
fn struct_delta_keys_include_window_and_atomic_updates() {
    let checked = module(concat!(
        "struct Recent { prices: rolling_window<f64, 2> }\n",
        "struct Batch { prices: atomic<list<f64>> }\n",
        "struct Pick<const i: i64, ...Ts> { prices: atomic<list<Ts[i]>> }\n",
        "struct Counts { sizes: rolling_window<i64, 2>\n ids: atomic<list<i64>> }\n",
        "fn check_updates(\n",
        "    a: set<delta<Recent>>,\n",
        "    b: dict<delta<Recent>, i64>,\n",
        "    c: set<delta<Batch>>,\n",
        "    d: dict<delta<Batch>, i64>,\n",
        "    e: set<delta<Pick<0, f64, i64>>>,\n",
        "    f: set<delta<Pick<1, f64, i64>>>,\n",
        "    g: set<delta<Counts>>,\n",
        "    h: dict<delta<Counts>, i64>,\n",
        ") {}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:8:12 type/key.unstable TYPE-1",
            "m.hgl:9:13 type/key.unstable TYPE-1",
            "m.hgl:10:12 type/key.unstable TYPE-1",
            "m.hgl:11:13 type/key.unstable TYPE-1",
            "m.hgl:12:12 type/key.unstable TYPE-1",
        ]
    );
}

/// TYPE-1, TYPE-14: the same key rules hold through 31 or 32 wrappers,
/// with an unrelated parameter still free, and after 255 siblings (#3422).
#[test]
fn generic_fields_cannot_hide_an_invalid_key() {
    use std::fmt::Write;

    let mut source = String::from("module m\nstruct W0<T> { items: set<T> }\n");
    for n in 1..=32 {
        writeln!(source, "struct W{n}<T> {{ part: W{}<T> }}", n - 1).unwrap();
    }
    source.push_str(
        r#"fn deep(
    a: W31<f64>, #! type/key.unstable TYPE-1
    b: W32<f64>, #! type/key.unstable TYPE-1
    c: W31<i64?>, #! type/nullable.key TYPE-14
    d: W32<i64?>, #! type/nullable.key TYPE-14
    e: W32<i64>,
) {}
struct Bag<K, V> { items: set<K>
    other: V }
struct Wrap<K, V> { bag: Bag<K, V> }
fn direct<U>(x: Bag<f64, U>) {} #! type/key.unstable TYPE-1
fn nested<U>(x: Wrap<f64, U>) {} #! type/key.unstable TYPE-1
fn safe<U>(x: Bag<i64, U>, y: Wrap<i64, U>) {}
struct Link<A, B> { next: Link<B, A>? = null
    items: set<A> }
fn swapped(x: Link<i64, f64>) {} #! type/key.unstable TYPE-1
fn cycle(x: Link<i64, str>) {}
struct Pad<T, const N: i64> { value: T }
struct Index<T> { entries: dict<T, i64> }
struct Wide<T> {
"#,
    );
    for n in 0..255 {
        writeln!(source, "    pad{n}: Pad<T, {n}>").unwrap();
    }
    source.push_str(
        r#"    last: Index<T>
}
fn wide(
    a: Wide<f64>, #! type/key.unstable TYPE-1
    b: Wide<i64?>, #! type/nullable.key TYPE-14
    c: Wide<i64>,
) {}
"#,
    );
    common::marked(&[("m.hgl", &source)]);
}

/// TYPE-1: an `atomic` and a window hide no key from the check of a struct
/// application, a call's parameter or a call's result (#2195).
#[test]
fn atomics_and_windows_cannot_hide_an_invalid_key() {
    common::marked(&[(
        "m.hgl",
        r#"module m
struct Whole<T> { items: atomic<set<T>> }
struct Maybe<T> { items: atomic<set<T>>? }
struct Keyed<T> { items: atomic<dict<T, i64>> }
struct Recent<T> { items: rolling_window<set<T>, 3> }
struct Bag<T> { items: set<T> }
struct Outer<T> { bag: atomic<Bag<T>>? }
struct Link<T> { value: T
    names: set<i64>
    next: atomic<Link<T>>? }
fn fields(
    a: Whole<f64>, #! type/key.unstable TYPE-1
    b: Maybe<f64>, #! type/key.unstable TYPE-1
    c: Keyed<f64>, #! type/key.unstable TYPE-1
    d: Recent<f64>, #! type/key.unstable TYPE-1
    e: Outer<f64>, #! type/key.unstable TYPE-1
) {}
fn safe(a: Whole<i64>, b: Maybe<i64>, c: Keyed<i64>, d: Recent<i64>, e: Outer<i64>, f: Link<f64>) {}
fn whole<T>(y: T, x: atomic<set<T>>? = null) -> bool { when { return true } }
fn recent<T>(y: T, x: rolling_window<set<T>, 3>? = null) -> bool { when { return true } }
fn given_whole<T>(y: T, s: str) -> atomic<set<T>> { when { let z = 1 } }
fn given_keyed<T>(y: T, s: str) -> atomic<dict<T, i64>> { when { let z = 1 } }
fn given_recent<T>(y: T, s: str) -> rolling_window<set<T>, 3> { when { let z = 1 } }
fn calls(y: f64, s: str) {
    let a = whole(y) #! type/key.unstable TYPE-1
    let b = recent(y) #! type/key.unstable TYPE-1
    let c = given_whole(y, s) #! type/key.unstable TYPE-1
    let d = given_keyed(y, s) #! type/key.unstable TYPE-1
    let e = given_recent(y, s) #! type/key.unstable TYPE-1
}
fn safe_calls(y: i64, s: str) {
    let a = whole(y)
    let b = recent(y)
    let c = given_whole(y, s)
    let d = given_keyed(y, s)
    let e = given_recent(y, s)
}
"#,
    )]);
}

/// TYPE-1, GEN-7: a key whose type only the graph instance settles is held to
/// the rule there: alone, inside a tuple, and in a tuple that a type pack
/// captures (#2115).
#[test]
fn a_key_that_settles_in_a_graph_instance_is_checked() {
    let mut source = String::from(
        r#"module m
operator predicate<T>(input: T) -> bool
impl const fn predicate<T>(input: T) -> bool => true
impl fn predicate(input: i64) -> bool { when { return input > 0 } }
fn take<...Ts>(args: ...Ts) -> bool { when { return true } }
"#,
    );
    let bodies = [
        "let z = {chosen,}\n    return true",
        "let z = {chosen: 1}\n    return true",
        "let z = ({chosen,}, 1)\n    return true",
        "return take(({chosen,}, 1))",
        "return take(({chosen: 1}, 1))",
        "return take({chosen,}, 1)",
    ];
    for (name, value, mark) in [
        ("float", "1.5", " #! type/key.unstable TYPE-1"),
        ("whole", "2", ""),
    ] {
        for (index, body) in bodies.iter().enumerate() {
            source.push_str(&format!(
                "fn {name}{index}<T>(const input: T) -> bool {{\n    \
                 let chosen = if predicate(input) {{ {value} }}\n    {body}\n}}\n\
                 fn run_{name}{index}() -> bool => {name}{index}(1){mark}\n"
            ));
        }
    }
    common::marked(&[("m.hgl", &source)]);
}

/// TYPE-1: generic structs, generic calls, operators, `instantiate`,
/// generic bodies, and inferred braced sets/dictionaries reject unstable
/// `f64`-containing keys and elements while accepting integer keys.
#[test]
fn generic_and_inferred_unstable_float_keys_are_rejected() {
    let checked = module(concat!(
        "struct Quote { price: f64 }\n",
        "struct Keyed<K> { keys: set<K> }\n",
        "struct BoxedKey<K> { v: K\n keys: set<K> }\n",
        "struct Wrapper<T> { inner: Keyed<T> }\n",
        "const fn make_set<T>(x: T) -> set<T> => {x,}\n",
        "const fn hold<T>(x: T) -> i64 {\n",
        "    let s: set<T> = {x,}\n",
        "    return 1\n",
        "}\n",
        "const fn outer<U>(y: U) -> set<U> => make_set(y)\n",
        "const fn make_inferred<T>(x: T) -> i64 {\n",
        "    let d = {x: 1}\n",
        "    return 1\n",
        "}\n",
        "operator wrap_set<T>(x: T) -> set<T>\n",
        "impl const fn wrap_set<T>(x: T) -> set<T> => {x,}\n",
        "fn use_types(\n",
        "    bad_struct: Keyed<f64>,\n",
        "    bad_wrap: Wrapper<Quote>,\n",
        "    ok_struct: Keyed<i64>,\n",
        "    ok_wrap: Wrapper<str>,\n",
        ") {}\n",
        "const fn calls() -> i64 {\n",
        "    let a = make_set(1.0)\n",
        "    let b = hold(1.0)\n",
        "    let c = outer(1.0)\n",
        "    let d = make_inferred(1.0)\n",
        "    let e = wrap_set(1.0)\n",
        "    let f = BoxedKey(v: 1.0, keys: {,})\n",
        "    let g = {1.0,}\n",
        "    let h = {1.0: 7}\n",
        "    let ok_a = make_set(1)\n",
        "    let ok_b = hold(1)\n",
        "    let ok_c = outer(1)\n",
        "    let ok_d = make_inferred(1)\n",
        "    let ok_e = wrap_set(1)\n",
        "    let ok_f = BoxedKey(v: 1, keys: {,})\n",
        "    let ok_g = {1,}\n",
        "    let ok_h = {1: 7}\n",
        "    return 0\n",
        "}\n",
        "instantiate make_set<f64>\n",
        "instantiate make_set<i64>\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:20:17 type/key.unstable TYPE-1",
            "m.hgl:21:15 type/key.unstable TYPE-1",
            "m.hgl:26:13 type/key.unstable TYPE-1",
            "m.hgl:27:13 type/key.unstable TYPE-1",
            "m.hgl:28:13 type/key.unstable TYPE-1",
            "m.hgl:29:13 type/key.unstable TYPE-1",
            "m.hgl:30:13 type/key.unstable TYPE-1",
            "m.hgl:31:13 type/key.unstable TYPE-1",
            "m.hgl:32:13 type/key.unstable TYPE-1",
            "m.hgl:33:13 type/key.unstable TYPE-1",
            "m.hgl:44:13 type/key.unstable TYPE-1",
        ]
    );
}

/// TYPE-1: indexed pack members (`Ts[key]`), explicit `instantiate`
/// bodies (struct applications, inferred constructors, inferred literals),
/// and pack projections inside `instantiate` check unstable float keys
/// while leaving non-float indexed pack members clean.
#[test]
fn indexed_pack_member_keys_and_instantiate_specializations_are_checked() {
    let checked = module(concat!(
        "struct Keyed<K> { keys: set<K> }\n",
        "struct BoxedKey<K> { v: K\n keys: set<K> }\n",
        "struct Pick<const key: i64, ...Ts> { keys: set<Ts[key]> }\n",
        "struct PickDict<const key: i64, ...Ts> { entries: dict<Ts[key], i64> }\n",
        "fn bad_pick(x: Pick<0, f64, i64>) {}\n",
        "fn bad_pick_dict(x: PickDict<0, f64, i64>) {}\n",
        "fn ok_pick(x: Pick<1, f64, i64>) {}\n",
        "const fn ctor_pick() -> i64 {\n",
        "    let bad = Pick<0, f64, i64>(keys: {1.0,})\n",
        "    let good = Pick<1, f64, i64>(keys: {1,})\n",
        "    return 0\n",
        "}\n",
        "const fn body_app<T>() -> i64 {\n",
        "    let k: Keyed<T> = Keyed(keys: {,})\n",
        "    return 1\n",
        "}\n",
        "const fn body_ctor<T>(x: T) -> i64 {\n",
        "    let k = BoxedKey(v: x, keys: {,})\n",
        "    return 1\n",
        "}\n",
        "const fn body_inferred<T>(x: T) -> i64 {\n",
        "    let d = {x: 1}\n",
        "    return 1\n",
        "}\n",
        "const fn hold_pack<...Ts>(x: ...Ts) -> i64 {\n",
        "    let s: set<tuple<...Ts>> = {,}\n",
        "    return 1\n",
        "}\n",
        "instantiate body_app<f64>\n",
        "instantiate body_ctor<f64>\n",
        "instantiate body_inferred<f64>\n",
        "instantiate hold_pack<i64, f64>\n",
        "instantiate hold_pack<f64, i64>\n",
        "instantiate body_app<i64>\n",
        "instantiate body_ctor<i64>\n",
        "instantiate body_inferred<i64>\n",
        "instantiate hold_pack<i64, str>\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:7:16 type/key.unstable TYPE-1",
            "m.hgl:8:21 type/key.unstable TYPE-1",
            "m.hgl:11:15 type/key.unstable TYPE-1",
            "m.hgl:31:13 type/key.unstable TYPE-1",
            "m.hgl:32:13 type/key.unstable TYPE-1",
            "m.hgl:33:13 type/key.unstable TYPE-1",
            "m.hgl:34:13 type/key.unstable TYPE-1",
            "m.hgl:35:13 type/key.unstable TYPE-1",
        ]
    );
    let messages: Vec<&str> = checked
        .findings
        .as_slice()
        .iter()
        .map(|d| d.message.as_str())
        .collect();
    assert!(
        messages.iter().any(|msg| msg.contains("tuple<i64, f64>")),
        "expected `tuple<i64, f64>` in diagnostics: {messages:?}"
    );
    assert!(
        messages.iter().any(|msg| msg.contains("tuple<f64, i64>")),
        "expected `tuple<f64, i64>` in diagnostics: {messages:?}"
    );
}

/// TYPE-14: "A set's element and a dictionary's key are never null and
/// take no `?`" (`nullable.key`): one that a literal's values infer, or
/// that a type argument or a call's instance makes of a generic
/// declaration, is held to it as a written one is (#2340).
#[test]
fn an_inferred_or_substituted_key_is_never_nullable() {
    let checked = module(concat!(
        "struct Bag<T> { items: set<T> }\n",
        "abstract struct Base<T> { items: set<T> }\n",
        "struct Kid: Base<i64?> { x: i64 }\n",
        "const fn one<T>(x: T) -> set<T> => {x,}\n",
        "const fn within<T>(x: T) -> i64 {\n",
        "    let s = {x,}\n",
        "    return 1\n",
        "}\n",
        "const fn open<T>(x: T?) -> i64 {\n",
        "    let s = {x,}\n",
        "    return 1\n",
        "}\n",
        "const fn all(x: i64?) {\n",
        "    let a = {x,}\n",
        "    let b = {x: 1}\n",
        "    let c = {1, null}\n",
        "    let d = one(x)\n",
        "    let e = one<i64?>(x)\n",
        "    let f = within(x)\n",
        "    let g = Bag<i64?>(items: {,})\n",
        "}\n",
        "const fn given(x: Bag<i64?>) -> i64 => 1\n",
        "fn graph(x: i64?) -> i64 => within(x)\n",
        "struct Tail<...Ts, K> {\n",
        "    tag: tuple<...Ts>\n",
        "    items: set<K>\n",
        "}\n",
        "const fn tail(x: Tail<str, bool, i64?>) -> i64 => 1\n",
        "const fn alone(x: Tail<i64?>) -> i64 => 1\n",
        "const fn head(x: Tail<i64?, i64>) -> i64 => 1\n",
        "const fn unstable(x: Tail<str, bool, f64>) -> i64 => 1\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:4:13 type/nullable.key TYPE-14",
            "m.hgl:11:13 type/nullable.key TYPE-14",
            "m.hgl:15:13 type/nullable.key TYPE-14",
            "m.hgl:16:13 type/nullable.key TYPE-14",
            "m.hgl:17:13 type/nullable.key TYPE-14",
            "m.hgl:18:13 type/nullable.key TYPE-14",
            "m.hgl:19:13 type/nullable.key TYPE-14",
            "m.hgl:20:13 type/nullable.key TYPE-14",
            "m.hgl:21:13 type/nullable.key TYPE-14",
            "m.hgl:23:19 type/nullable.key TYPE-14",
            "m.hgl:24:29 type/nullable.key TYPE-14",
            "m.hgl:29:18 type/nullable.key TYPE-14",
            "m.hgl:30:19 type/nullable.key TYPE-14",
            "m.hgl:32:22 type/key.unstable TYPE-1",
        ],
        "{}",
        checked.report
    );

    let admitted = module(concat!(
        "struct Quote { note: str? }\n",
        "struct Bag<T> { items: set<T> }\n",
        "struct Row<T> { items: list<T?> }\n",
        "const fn one<T>(x: T) -> set<T> => {x,}\n",
        "const fn all(q: Quote, x: i64?) {\n",
        "    let a: set<i64> = {x,}\n",
        "    let b = {q,}\n",
        "    let c = Bag(items: {q,})\n",
        "    let d = Row<i64>(items: [null])\n",
        "    let e = one(q)\n",
        "    let f: dict<str, i64?> = {\"a\": null}\n",
        "}\n",
    ));
    assert!(admitted.summary().is_empty(), "{}", admitted.report);
}

/// FN-1, TYPE-9, TYPE-12: an ordinary position checks the instantiated
/// fields of a named type, including inherited and nested fields.
#[test]
fn named_windows_reject_in_written_ordinary_positions() {
    let checked = module(concat!(
        "struct Quote { w: rolling_window<i64, 2> }\n",
        "abstract struct Base<T> { levels: dict<i64, rolling_window<T, 2>> }\n",
        "struct Live<T>: Base<T> { id: i64 }\n",
        "struct Link<T> { next: Link<T>?\n    value: T }\n",
        "const fn read(q: Quote) -> bool => true\n",
        "native const fn hold() -> Live<i64>\n",
        "const fn nested(q: tuple<Link<i64>, Link<Quote>>) -> bool => true\n",
        "native fn payload(q: atomic<list<Quote>>)\n",
        "native fn optional() -> Quote?\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:7:18 type/type.not_ordinary FN-1",
            "m.hgl:8:27 type/type.not_ordinary FN-1",
            "m.hgl:9:37 type/type.not_ordinary FN-1",
            "m.hgl:10:34 type/type.not_ordinary TYPE-9",
            "m.hgl:11:25 type/type.not_ordinary TYPE-14",
        ]
    );
}

/// TYPE-9, TYPE-12, TYPE-16: delta arguments and atomics written in
/// fields or parent applications are allowed in an ordinary struct.
#[test]
fn named_ordinary_types_keep_delta_and_field_atomic_boundaries() {
    let checked = module(concat!(
        "struct Quote { w: rolling_window<i64, 2> }\n",
        "struct Tree { children: atomic<list<Tree>> = [] }\n",
        "struct TimedValue<T> { value: delta<T> }\n",
        "struct Outer<T> { inner: TimedValue<T> }\n",
        "struct Box<T> { value: T }\n",
        "struct Holder { box: Box<atomic<list<i64>>> }\n",
        "abstract struct Base<T> { value: T }\n",
        "struct Kid: Base<atomic<list<i64>>> { id: i64 }\n",
        "struct Saved<T> { levels: delta<dict<i64, rolling_window<T, 2>>> }\n",
        "const fn a(x: Tree, y: Holder, z: Kid) -> bool => true\n",
        "const fn b(x: Saved<i64>, y: Outer<atomic<list<i64>>>) -> bool => true\n",
        "native fn c(saved: atomic<TimedValue<Quote>>, q: Quote?) -> Quote\n",
    ));
    assert!(checked.summary().is_empty(), "{:?}", checked.summary());
}

/// FN-1, TYPE-12: an explicit atomic type argument still counts if a
/// nested struct uses that argument outside a delta.
#[test]
fn named_arguments_follow_their_ordinary_field_uses() {
    let checked = module(concat!(
        "struct Box<T> { value: T }\n",
        "struct Outer<T> { inner: Box<T> }\n",
        "const fn bad(x: Outer<atomic<list<i64>>>) -> bool => true\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:4:17 type/type.not_ordinary FN-1"]
    );
}

/// TYPE-12, TYPE-14: nullable generic arguments and value-function locals require
/// an ordinary base, including when a generic argument is used in a delta.
#[test]
fn nullable_named_windows_reject_in_generic_arguments_and_value_locals() {
    let checked = module(concat!(
        "struct Quote { w: rolling_window<i64, 2> }\n",
        "struct TimedValue<T> { value: delta<T> }\n",
        "const fn saved(x: TimedValue<Quote?>) -> bool => true\n",
        "const fn local() -> bool {\n",
        "    let v: Quote? = null\n",
        "    return v == null\n",
        "}\n",
        "struct Box<T> { value: T }\n",
        "const fn boxed(x: Box<Quote?>) -> bool => true\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:4:30 type/type.not_ordinary TYPE-14",
            "m.hgl:6:12 type/type.not_ordinary TYPE-12",
            "m.hgl:10:23 type/type.not_ordinary TYPE-14",
        ]
    );
}

/// TYPE-1 and SVC-42 diagnose a concrete unstable descendant at a key use.
#[test]
fn abstract_key_places_check_the_type_before_widening() {
    let checked = module(
        r#"abstract struct Instrument { id: str }
struct Terms { strike: f64 }
struct Deal : Instrument { terms: Terms }
subscribe marks(key: atomic<Instrument>) -> f64

const fn insert(what: Deal) {
    let basket: set<Instrument> = {what,}
    let book: dict<Instrument, i64> = {what: 1}
    let nested: set<tuple<str, Instrument>> = {("deal", what),}
    let listed: set<list<Instrument>> = {[what],}
}
const fn lookup(what: Deal, book: dict<Instrument, i64>) -> i64 => book[what]
const fn edit(what: Deal) {
    var book: dict<Instrument, i64> = {:}
    book[what] = 1
}
fn client(what: atomic<Deal>) -> f64 => marks(what)
"#,
    );
    let failures: Vec<_> = checked
        .findings
        .iter()
        .filter(|finding| finding.code == "type/key.unstable")
        .collect();
    assert_eq!(failures.len(), 7, "{}", checked.report);
    for failure in failures {
        assert_eq!(failure.primary, "what");
        assert!(failure.message.contains("Deal.terms"));
    }
    let warnings: Vec<_> = checked
        .findings
        .iter()
        .filter(|finding| finding.code.ends_with("key.unstable_struct"))
        .collect();
    assert_eq!(warnings.len(), 7, "{}", checked.report);
    assert!(
        warnings
            .iter()
            .all(|warning| warning.message.contains("Deal.terms"))
    );
}

/// TYPE-1 and TYPE-25: a report at a key that goes by a whole abstract struct
/// suggests the parts that it can go by. No path leads into a list.
#[test]
fn an_unstable_key_suggests_its_parts() {
    let checked = module(
        r#"abstract struct Instrument { id: str }
struct Option : Instrument { strike: f64 }
struct Leg { what: Instrument?
 size: i64
 fee: f64
 past: list<Instrument> }
subscribe marks(key: atomic<Instrument>) -> f64
const fn direct(x: Option) { let s: set<Instrument> = {x,} }
const fn paired(x: Option) { let s: set<tuple<str, Instrument>> = {("a", x),} }
const fn leg_of(x: Option) {
    let s: set<Leg with key {type, .what}> = {Leg(what: x, size: 1, fee: 0.5, past: []),}
}
fn client(x: atomic<Option>) -> f64 => marks(x)
"#,
    );
    assert_eq!(checked.front_end_errors, 0, "{}", checked.report);
    for (line, key) in [
        (8, "atomic<Instrument> with key {.id}"),
        (9, "Instrument with key {.id}"),
        (10, "tuple<str, Instrument with key {.id}>"),
        (12, "Leg with key {type, .what.id}"),
    ] {
        let at = format!("m.hgl:{line}:");
        assert!(
            checked
                .findings
                .iter()
                .any(|finding| finding.at.starts_with(&at)
                    && finding.code.ends_with("key.unstable_struct")),
            "{line}: {}",
            checked.report
        );
        let note = format!("name the parts that the key goes by: `{key}`");
        assert!(checked.report.contains(&note), "{note}: {}", checked.report);
    }
    let rejected: Vec<_> = checked
        .findings
        .iter()
        .filter(|finding| finding.code == "type/key.unstable")
        .map(|finding| finding.primary.as_str())
        .collect();
    assert_eq!(rejected, ["x"; 4], "{}", checked.report);
}

/// The keys that the warnings of `source` suggest.
fn suggested_keys(source: &str) -> Vec<String> {
    let checked = module(source);
    assert_eq!(checked.front_end_errors, 0, "{}", checked.report);
    assert!(!checked.rejected, "{}", checked.report);
    let lead = "name the parts that the key goes by: `";
    checked
        .report
        .lines()
        .filter_map(|line| line.split_once(lead))
        .map(|(_, key)| key.trim_end_matches('`').to_string())
        .collect()
}

/// TYPE-1 and TYPE-25.10: where no path leads on from the written parts, the
/// suggestion leaves them out and names other fields of the struct.
#[test]
fn a_part_with_no_path_onward_gives_way_to_other_fields() {
    let suggested = suggested_keys(
        r#"abstract struct Instrument { id: str }
struct Option : Instrument { strike: f64 }
struct Leg { id: str
 past: list<Instrument> }
struct Past { past: list<Instrument> }
const fn plain(held: set<Leg with key {.past}>) {}
const fn typed(held: set<Leg with key {type, .past}>) {}
const fn none(held: set<Past with key {.past}>) {}
"#,
    );
    assert_eq!(
        suggested,
        ["Leg with key {.id}", "Leg with key {type, .id}"]
    );
}

/// TYPE-1: with two fields of one struct at each level, the paths double with
/// each. The suggestion names a few, and finds them without walking them all,
/// also where no path ends in a part.
#[test]
fn a_suggestion_is_small_where_paths_double_at_each_level() {
    let levels = |abstract_field: &str, first: &str| {
        let mut source = format!(
            "abstract struct Instrument {{ {abstract_field} }}\n\
             struct Option : Instrument {{ strike: f64 }}\n\
             struct L0 {{ a: Instrument\n b: Instrument }}\n"
        );
        for level in 1..40 {
            let below = level - 1;
            source += &format!("struct L{level} {{ a: L{below}\n b: L{below} }}\n");
        }
        source + &format!("struct Top {{ {first}a: L39 }}\nconst fn held(x: set<Top>) {{}}\n")
    };
    let [deep] = &suggested_keys(&levels("id: str", ""))[..] else {
        panic!("one suggestion")
    };
    assert_eq!(deep.matches(".id").count(), 8, "{deep}");
    let none = suggested_keys(&levels("", ""));
    assert_eq!(none, [] as [&str; 0]);
    let near = suggested_keys(&levels("", "name: str\n "));
    assert_eq!(near, ["Top with key {.name}"]);
}

/// TYPE-1 and TYPE-25.3: a key that names stable parts neither rejects nor
/// warns, whatever the struct holds beside them.
#[test]
fn stable_parts_of_an_abstract_key_accept_an_unstable_struct() {
    let checked = module(
        r#"abstract struct Instrument { id: str }
struct Option : Instrument { strike: f64 }
struct Leg { what: Instrument? }
subscribe marks(key: atomic<Instrument> with key {.id}) -> f64
const fn sets(x: Option) {
    let a: set<Instrument with key {.id}> = {x,}
    let b: set<tuple<str, Instrument with key {.id}>> = {("a", x),}
    let c: set<Leg with key {.what.id}> = {Leg(what: x),}
}
const fn book(x: Option, held: dict<Instrument with key {type, .id}, i64>) -> i64 {
    let made: dict<Instrument with key {.id}, i64> = {x: 1}
    return made[x] + held[x]
}
fn client(x: atomic<Option>) -> f64 => marks(x)
"#,
    );
    assert_eq!(checked.front_end_errors, 0, "{}", checked.report);
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// TYPE-1 and GEN-39f: inference can make a generic descendant known in a
/// callback in a different module from the written key type.
#[test]
fn inferred_generic_descendant_warns_at_a_written_key() {
    let checked = check(&[
        (
            "assets.hgl",
            r#"module assets
export abstract struct Asset { symbol: str }
export const fn count(asset: Asset) -> i64 {
    let held: set<Asset> = {asset,}
    return len(held)
}
"#,
        ),
        (
            "m.hgl",
            r#"module m
use assets::{Asset, count}
struct Priced<T> : Asset { price: T }
const fn run_value(f: const fn(i64) -> i64) -> i64 => f(1)
const fn total() -> i64 =>
    run_value(fn(x: i64) -> i64 { x + count(Priced(symbol: "GBP", price: 0.0)) })
"#,
        ),
    ]);
    assert!(!checked.rejected, "{}", checked.report);
    let warnings: Vec<_> = checked
        .findings
        .iter()
        .filter(|finding| finding.code.ends_with("key.unstable_struct"))
        .collect();
    assert_eq!(warnings.len(), 1, "{}", checked.report);
    assert!(warnings[0].at.starts_with("assets.hgl:"));
    assert!(warnings[0].message.contains("Priced<f64>.price"));
}

/// Checks that `uses`, beside a generic descendant of `Asset`, makes
/// `Priced<f64>` known, so that a written `set<Asset>` warns once.
fn warns_of_priced_f64(uses: &str) {
    let checked = module(&format!(
        "{uses}{}",
        r#"abstract struct Asset { symbol: str }
struct Priced<T> : Asset { price: T }
const fn count(asset: Asset) -> i64 {
    let held: set<Asset> = {asset,}
    return len(held)
}
"#
    ));
    assert!(!checked.rejected, "{}", checked.report);
    let warnings: Vec<_> = checked
        .findings
        .iter()
        .filter(|finding| finding.code.ends_with("key.unstable_struct"))
        .collect();
    assert_eq!(warnings.len(), 1, "{}", checked.report);
    assert!(warnings[0].message.contains("Priced<f64>.price"));
}

/// TYPE-1, GEN-10 and GEN-39f: a field that selects a member of the struct's
/// pack makes the descendant application known.
#[test]
fn a_pack_member_makes_a_generic_descendant_known() {
    warns_of_priced_f64(
        r#"struct Wrapper<const i: i64, ...Ts> { item: Priced<Ts[i]>? }
const fn observe(wrapper: Wrapper<0, f64>) {}
"#,
    );
}

/// TYPE-1, GEN-10d and GEN-39f: where a constructor infers how the arguments
/// split between two packs, a field that selects a member of the second one
/// makes the descendant application known.
#[test]
fn an_inferred_pack_split_makes_a_generic_descendant_known() {
    warns_of_priced_f64(
        r#"const FIRST: i64 = 0
struct Split<...As, ...Bs> {
    left: tuple<...As>
    right: tuple<...Bs>
    item: Priced<Bs[FIRST]>?
}
const fn made() -> i64 {
    let split = Split(left: ("a", 1), right: (0.0, true), item: null)
    return len(split.left[0])
}
"#,
    );
}

/// TYPE-1 and GEN-39f: a specialized field makes its descendant application known.
#[test]
fn specialized_member_makes_a_generic_descendant_known() {
    warns_of_priced_f64(
        r#"struct Wrapper<T> { item: Priced<T>? }
const fn observe(wrapper: Wrapper<f64>) {}
"#,
    );
}

/// TYPE-25.3,6,7,10. A key can omit unstable fields, and a loop
/// receives the underlying struct, including the fields that were omitted.
#[test]
fn a_struct_key_selects_fields_and_keeps_the_member_type() {
    let checked = module(concat!(
        "struct Bond { id: str\n rate: f64 }\n",
        "struct Leg { what: Bond? }\n",
        "const fn rates(held: set<Bond with key {.id, type}>) -> f64 {\n",
        "    for bond in held { return bond.rate }\n",
        "    return 0.0\n",
        "}\n",
        "const fn legs(a: Leg, b: Leg) -> set<Leg with key {.what.id}> => {a, b}\n",
        "const fn book(a: Bond) -> dict<tuple<str, Bond with key {.id}>, i64> => {(\"a\", a): 1}\n",
    ));
    assert_eq!(checked.front_end_errors, 0, "{}", checked.report);
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    assert!(signature(&checked, "rates").contains("set<Bond with key {type, .id}>"));
}

/// TYPE-25.3,6,10 and TYPE-14. Invalid selections are diagnosed before
/// evaluating stability. The key's parts belong to collection identity.
#[test]
fn invalid_struct_key_parts_and_distinct_keys() {
    for (key, code) in [
        ("str with key {type}", "type/key.form"),
        ("Bond with key {.id, .id}", "type/key.form"),
        ("Bond with key {type, type}", "type/key.form"),
        ("Leg with key {.what, .what.id}", "type/key.form"),
        ("Bond with key {.id.length}", "type/key.form"),
        ("Bond with key {.absent}", "name/member.unknown"),
        ("Leg with key {.what.rate}", "type/key.unstable"),
        ("Bond? with key {.id}", "type/nullable.key"),
        ("atomic<Bond> with key {.id}", "type/type.not_ordinary"),
    ] {
        let checked = module(&format!(
            "struct Bond {{ id: str\n rate: f64 }}\nstruct Leg {{ what: Bond? }}\nfn bad(x: set<{key}>) {{}}\n"
        ));
        assert_eq!(checked.front_end_errors, 0, "{}", checked.report);
        assert_eq!(
            checked
                .findings
                .iter()
                .map(|finding| finding.code.as_str())
                .collect::<Vec<_>>(),
            [code],
            "{key}: {}",
            checked.report
        );
    }
    let checked = module(concat!(
        "struct Bond { id: str }\n",
        "const fn wrong(x: set<Bond with key {.id}>) -> set<Bond with key {type, .id}> => x\n",
    ));
    assert_eq!(checked.findings.len(), 1, "{}", checked.report);
    assert_eq!(checked.findings[0].code, "type/type.mismatch");
}

/// TYPE-25, EXPR-9. A rate outside the key cannot distinguish constants.
#[test]
fn constant_dictionary_keys_use_the_selected_fields() {
    let checked = module(concat!(
        "struct Bond { id: str\n rate: f64 }\n",
        "const fn book() -> dict<Bond with key {.id}, i64> => {\n",
        "    Bond(id: \"A\", rate: 1.0): 1, Bond(id: \"A\", rate: 2.0): 2\n",
        "}\n",
    ));
    assert_eq!(checked.front_end_errors, 0, "{}", checked.report);
    assert_eq!(checked.findings.len(), 1, "{}", checked.report);
    assert_eq!(checked.findings[0].code, "type/dict.duplicate_key");
}

/// TYPE-25.7-8 and GEN-2b. Infer a keyed T from the set and return
/// the ordinary T. Explicit key parts on T select the same set.
#[test]
fn generic_members_lose_parts_only_outside_a_key() {
    let checked = module(concat!(
        "struct Bond { id: str\n rate: f64 }\n",
        "const fn first<T>(held: set<T>, fallback: T) -> T {\n",
        "    for item in held { return item }\n",
        "    return fallback\n",
        "}\n",
        "const fn keep<T>(held: set<T with key {.id}>) -> set<T with key {.id}> => held\n",
        "const fn sample(held: set<Bond with key {.id}>, fallback: Bond) -> Bond {\n",
        "    let bond: Bond = first(keep(held), fallback)\n",
        "    return first<Bond with key {.id}>(held, bond)\n",
        "}\n",
    ));
    assert_eq!(checked.front_end_errors, 0, "{}", checked.report);
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// GEN-2b.8, TYPE-25.7: an expected list leaves key parts open, but
/// spelling the type argument without parts fixes a whole-struct key.
#[test]
fn expected_values_and_explicit_type_arguments_decide_different_key_facts() {
    let checked = module(concat!(
        "struct Share { id: str }\n",
        "const fn items<T>(held: set<T>) -> list<T> => []\n",
        "const fn inferred(held: set<Share with key {.id}>) -> list<Share> => items(held)\n",
        "const fn written(held: set<Share with key {.id}>) -> list<Share> => items<Share>(held)\n",
    ));
    assert_eq!(checked.front_end_errors, 0, "{}", checked.report);
    assert_eq!(checked.findings.len(), 1, "{}", checked.report);
    assert_eq!(checked.findings[0].code, "type/type.mismatch");
    assert!(
        checked.findings[0].at.starts_with("m.hgl:5:"),
        "{}",
        checked.report
    );
}

/// ERR-9, TYPE-25.3: reading a rejected local does not report its key
/// again. A new specialization that creates an invalid key still rejects.
#[test]
fn rejected_collection_keys_are_reported_at_their_origin() {
    let checked = module(concat!(
        "struct Bond { id: str\n rate: f64 }\n",
        "const fn read<T>(held: set<T>) -> i64 => 0\n",
        "const fn make<T>(bond: T) -> set<T> => {bond,}\n",
        "const fn sample(bond: Bond) -> i64 {\n",
        "    let held: set<Bond with key {.rate}> = {bond,}\n",
        "    let count = read(held)\n",
        "    let other = make(bond)\n",
        "    return count\n",
        "}\n",
    ));
    assert_eq!(checked.front_end_errors, 0, "{}", checked.report);
    assert_eq!(checked.findings.len(), 2, "{}", checked.report);
    for (finding, line) in checked.findings.iter().zip([7, 9]) {
        assert_eq!(finding.code, "type/key.unstable");
        assert!(
            finding.at.starts_with(&format!("m.hgl:{line}:")),
            "{}",
            checked.report
        );
    }
}

/// TYPE-25.3,8: an argument must be well formed even when no key
/// position survives substitution.
#[test]
fn selectors_are_checked_before_a_plain_generic_use() {
    for (ty, code, token) in [
        ("str with key {type}", "type/key.form", "str"),
        (
            "Bond? with key {.missing}",
            "name/member.unknown",
            "missing",
        ),
        ("Bond with key {.id.length}", "type/key.form", "length"),
        ("Bond with key {.id, .id}", "type/key.form", ".id"),
        ("Bond with key {.absent}", "name/member.unknown", "absent"),
        ("Bond with key {.rate}", "type/key.unstable", ".rate"),
    ] {
        let line = format!(
            "const fn bad() -> {base} => identity<{ty}>({value})",
            base = ty.split_whitespace().next().unwrap(),
            value = if ty.starts_with("Bond?") {
                "null"
            } else if ty.starts_with("str") {
                "\"a\""
            } else {
                "Bond(id: \"a\", rate: 1.0)"
            }
        );
        let checked = module(&format!(
            "struct Bond {{ id: str\n rate: f64 }}\nconst fn identity<T>(x: T) -> T => x\n{line}\n"
        ));
        assert_eq!(checked.front_end_errors, 0, "{}", checked.report);
        let column = line.rfind(token).unwrap() + 1;
        assert!(
            checked
                .findings
                .iter()
                .any(|finding| finding.code == code && finding.at == format!("m.hgl:5:{column}")),
            "{}",
            checked.report
        );
    }
}

/// GEN-2b.8: a key occurrence can follow a plain occurrence in the same
/// operand. A named result can forward that key to another declaration.
#[test]
fn key_positions_follow_the_receiving_binder() {
    let checked = module(concat!(
        "struct Bond { id: str }\n",
        "struct Pair<U> { item: U }\n",
        "struct Box<T> { value: T\n other: Pair<i64> }\n",
        "struct Bucket<T> { items: set<T> }\n",
        "struct Wrapped<T> { bucket: Bucket<T> }\n",
        "struct Fixed<T> { items: set<T with key {.id}> }\n",
        "const fn plain(x: Box<Bond with key {.id}>) -> Box<Bond> => x\n",
        "const fn fixed(x: Fixed<Bond with key {type}>) -> Fixed<Bond> => x\n",
        "const fn collect<T>(x: tuple<T, set<T>>) -> Bucket<T> => Bucket(items: x[1])\n",
        "const fn sample(x: tuple<Bond, set<Bond with key {.id}>>) -> Bucket<Bond with key {.id}> {\n",
        "    let result_box = collect(x)\n",
        "    return result_box\n",
        "}\n",
        "const fn keep(x: Wrapped<Bond with key {.id}>) -> Bucket<Bond with key {.id}> => x.bucket\n",
    ));
    assert_eq!(checked.front_end_errors, 0, "{}", checked.report);
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    assert!(signature(&checked, "keep").contains("Wrapped<Bond with key {.id}>"));
}

/// TYPE-25.8, GEN-10 (#4614): a pack passed on gives each of its entries to
/// the parameter that takes it, so an entry keeps its key parts where that
/// parameter stands in a key, and drops them where it does not.
#[test]
fn key_parts_follow_each_entry_of_a_forwarded_pack() {
    let checked = module(concat!(
        "struct Bond { id: str }\n",
        "struct Inner<A, ...Xs> { first: A\n rest: set<tuple<...Xs>> }\n",
        "struct Outer<...Ts> { inner: Inner<...Ts> }\n",
        "struct Shifted<...Ts> { inner: Inner<i64, ...Ts> }\n",
        "struct Last<...Xs, A> { first: tuple<...Xs>\n rest: set<A> }\n",
        "struct Ends<...Ts, B> { inner: Last<...Ts>\n other: B }\n",
        "fn second(x: Outer<i64, Bond with key {.id}>) {}\n",
        "fn first(x: Outer<Bond with key {.id}, i64>) {}\n",
        "fn both(x: Outer<Bond with key {.id}, Bond with key {.id}>) {}\n",
        "fn shifted(x: Shifted<Bond with key {.id}>) {}\n",
        "fn ends(x: Ends<Bond with key {.id}, Bond with key {.id}, Bond with key {.id}>) {}\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    for (name, ty) in [
        ("second", "Outer<i64, Bond with key {.id}>"),
        ("first", "Outer<Bond, i64>"),
        ("both", "Outer<Bond, Bond with key {.id}>"),
        ("shifted", "Shifted<Bond with key {.id}>"),
        ("ends", "Ends<Bond, Bond with key {.id}, Bond>"),
    ] {
        let Detail::Callable(signature) = detail(&checked, name) else {
            panic!()
        };
        assert_eq!(signature.parameters[0].ty.to_string(), ty, "{name}");
    }
}

/// TYPE-25.8, GEN-30 (#4614): `...tuple<...Ts>` inside a pattern gives the
/// whole pack in each entry, so an entry reaches the key through the last one
/// too. A pattern that names no such list gives each entry its own place.
#[test]
fn key_parts_follow_a_pack_given_whole_inside_a_pattern() {
    let checked = module(concat!(
        "struct Bond { id: str }\n",
        "struct Last<...Xs, A> { first: tuple<...Xs>\n rest: set<A> }\n",
        "struct Nested<...Ts> { inner: Last<...tuple<tuple<...Ts>, Ts>> }\n",
        "struct Each<...Ts> { inner: Last<...tuple<Ts, i64>> }\n",
        "fn nested(x: Nested<Bond with key {.id}, i64>) {}\n",
        "fn first(x: Each<Bond with key {.id}, i64>) {}\n",
        "fn last(x: Each<i64, Bond with key {.id}>) {}\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    for (name, ty) in [
        ("nested", "Nested<Bond with key {.id}, i64>"),
        ("first", "Each<Bond, i64>"),
        ("last", "Each<i64, Bond with key {.id}>"),
    ] {
        let Detail::Callable(signature) = detail(&checked, name) else {
            panic!()
        };
        assert_eq!(signature.parameters[0].ty.to_string(), ty, "{name}");
    }
}

/// TYPE-25.8, GEN-17 (#4614): `Ts[k]` is the entry that a known `k` selects,
/// and no other entry reaches a key through it.
#[test]
fn key_parts_follow_the_selected_entry_of_a_pack() {
    let checked = module(concat!(
        "const SECOND: i64 = 1\n",
        "struct Bond { id: str }\n",
        "struct Last<...Xs, A> { first: tuple<...Xs>\n rest: set<A> }\n",
        "struct Indexed<const k: i64, ...Ts> { inner: Last<...tuple<Ts[k], Ts>> }\n",
        "struct Through<const n: i64, ...Ts> { inner: Indexed<n, ...Ts> }\n",
        "struct Fixed<...Ts> { items: set<Ts[SECOND]>\n rest: tuple<...Ts> }\n",
        "fn other(x: Indexed<1, Bond with key {.id}, i64>) {}\n",
        "fn chosen(x: Indexed<0, Bond with key {.id}, i64>) {}\n",
        "fn from_end(x: Indexed<-2, Bond with key {.id}, i64>) {}\n",
        "fn last(x: Indexed<0, i64, Bond with key {.id}>) {}\n",
        "fn through(x: Through<1, Bond with key {.id}, i64>) {}\n",
        "fn named(x: Fixed<Bond with key {.id}, Bond with key {.id}>) {}\n",
        "const LAST: i64 = -(SECOND)\n",
        "struct Final<...Ts> { items: set<Ts[LAST]>\n rest: tuple<...Ts> }\n",
        "fn final_entry(x: Final<Bond with key {.id}, Bond with key {.id}>) {}\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    for (name, ty) in [
        ("other", "Indexed<1, Bond, i64>"),
        ("chosen", "Indexed<0, Bond with key {.id}, i64>"),
        ("from_end", "Indexed<-2, Bond with key {.id}, i64>"),
        ("last", "Indexed<0, i64, Bond with key {.id}>"),
        ("through", "Through<1, Bond, i64>"),
        ("named", "Fixed<Bond, Bond with key {.id}>"),
        ("final_entry", "Final<Bond, Bond with key {.id}>"),
    ] {
        let Detail::Callable(signature) = detail(&checked, name) else {
            panic!()
        };
        assert_eq!(signature.parameters[0].ty.to_string(), ty, "{name}");
    }
}

/// TYPE-25.8, GEN-10, GEN-17 (#4614): which entry an index selects, and which
/// parameter takes an argument, is known once each pack is expanded.
#[test]
fn key_parts_wait_for_a_pack_yet_to_be_expanded() {
    let checked = module(concat!(
        "struct Bond { id: str }\n",
        "struct Pick<const k: i64, ...Ts> { keys: set<Ts[k]>\n all: tuple<...Ts> }\n",
        "struct Last<...Xs, A> { first: tuple<...Xs>\n rest: set<A> }\n",
        "struct Third<...Rest> { inner: Pick<2, ...Rest, Bond with key {.id}> }\n",
        "struct First<...Rest> { inner: Pick<0, ...Rest, Bond with key {.id}> }\n",
        "struct End<...Rest> { inner: Last<...Rest, Bond with key {.id}> }\n",
        "struct Start<...Rest> { inner: Last<Bond with key {.id}, ...Rest> }\n",
        "const fn third(x: Third<i64, i64>) -> Pick<2, i64, i64, Bond with key {.id}> => x.inner\n",
        "const fn first(x: First<i64, i64>) -> Pick<0, i64, i64, Bond> => x.inner\n",
        "const fn end(x: End<i64>) -> Last<i64, Bond with key {.id}> => x.inner\n",
        // LEX-9: start is reserved for the hook.
        "const fn from_start(x: Start<i64>) -> Last<Bond, i64> => x.inner\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    for (name, ty) in [
        ("third", "Pick<2, i64, i64, Bond with key {.id}>"),
        ("first", "Pick<0, i64, i64, Bond>"),
        ("end", "Last<i64, Bond with key {.id}>"),
        ("from_start", "Last<Bond, i64>"),
    ] {
        let mut fields = Vec::new();
        hgl_analyser::hir::walk_statements(&common::body(&checked, name).statements, &mut |expr| {
            if matches!(expr.kind, hgl_analyser::hir::ExprKind::Field { .. }) {
                fields.push(expr.ty.to_string());
            }
        });
        assert_eq!(fields, [ty], "{name}");
    }
}

/// TYPE-25.8 (#4614): the parts are kept through any number of widths of one
/// struct, whichever field is read last.
#[test]
fn key_parts_survive_many_widths_of_one_struct() {
    let wide = |index: usize| format!("    f{index}: Last<T{}>\n", ", i64".repeat(index));
    let fields: String = (1..=300).map(wide).collect();
    let key = "    key: Last<T>\n";
    for fields in [format!("{key}{fields}"), format!("{fields}{key}")] {
        let checked = module(&format!(
            "struct Bond {{ id: str }}\n\
             struct Last<...Xs, A> {{\n    first: tuple<...Xs>\n    rest: set<A>\n}}\n\
             struct Many<T> {{\n{fields}}}\n\
             fn held(x: Many<Bond with key {{.id}}>) {{}}\n"
        ));
        assert_eq!(checked.summary(), NONE, "{}", checked.report);
        assert!(signature(&checked, "held").contains("Many<Bond with key {.id}>"));
    }
}

/// GEN-13, TYPE-25.8 (#4614): a struct that applies itself to an ever longer
/// pack is reported, and the walk to its keys ends.
#[test]
fn an_ever_longer_pack_with_key_parts_is_reported() {
    for field in [
        "Grown<...Ts, i64>",
        // Each step gives every entry of the pack to every place.
        "Grown<...tuple<tuple<...Ts>, Ts>, i64>",
    ] {
        let checked = module(&format!(
            "struct Bond {{ id: str }}\n\
             struct Grown<...Ts> {{ rest: list<{field}> }}\n\
             fn held(x: Grown<Bond with key {{.id}}>) {{}}\n"
        ));
        assert!(
            (checked.findings.iter()).any(|found| found.rule == "GEN-13" || found.rule == "TYPE-6"),
            "{field}: {}",
            checked.report
        );
    }
}

/// TYPE-18, FMT-5, TEN-9: reflection uses value text, generated HGL uses literals.
#[test]
fn reflected_temporal_arguments_use_value_text() {
    let checked = module(concat!(
        "struct Day<const D: date> { value: i64 }\n",
        "struct TimeOfDay<const T: time> { value: i64 }\n",
        "struct Stamp<const D: datetime> { value: i64 }\n",
        "struct Term<const T: tenor> { value: i64 }\n",
        "fn held(a: Day<@2026-01-02>, b: TimeOfDay<@09:30>, c: TimeOfDay<@09:30:00.25>,\n",
        "    d: Stamp<@2026-01-02T00:30+01:00>, e: Term<1Y>, f: Term<12M>, g: Term<8D>) {}\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    let Detail::Callable(held) = detail(&checked, "held") else {
        panic!()
    };
    let types = &held.parameters;
    let text: Vec<_> = types.iter().map(|p| p.ty.canonical_spelling()).collect();
    assert_eq!(
        text,
        [
            "Day<2026-01-02>",
            "TimeOfDay<09:30:00>",
            "TimeOfDay<09:30:00.250000>",
            "Stamp<2026-01-01T23:30:00Z>",
            "Term<1Y>",
            "Term<1Y>",
            "Term<1W1D>"
        ]
    );
    assert_eq!(types[4].ty.identity(), types[5].ty.identity());
    assert_eq!(types[4].ty, types[5].ty);
    let source = |index: usize| {
        hgl_analyser::Argument::Type(types[index].ty.clone())
            .display_with_aliases(&|_, _| Some("m"))
            .to_string()
    };
    assert_eq!(source(0), "m::Day<@2026-01-02>");
    assert_eq!(source(2), "m::TimeOfDay<@09:30:00.25>");
    assert_eq!(source(3), "m::Stamp<@2026-01-01T23:30Z>");
}

/// TYPE-18, TYPE-25.6: reflection follows specialized declaration order.
#[test]
fn canonical_key_paths_use_specialized_field_order_and_parseable_wrappers() {
    let checked = module(concat!(
        "struct Item { z: str\n a: str }\n",
        "struct Box<T> { item: T }\n",
        "fn direct(x: set<Item with key {.a, type, .z}>) {}\n",
        "fn held(x: set<Box<Item> with key {.item.a, .item.z}>) {}\n",
        "subscribe prices(x: atomic<Item> with key {.z}) -> i64\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    for (name, suffix) in [
        ("direct", " with key {type, .z, .a}>"),
        ("held", " with key {.item.z, .item.a}>"),
        ("prices", "> with key {.z}"),
    ] {
        let Detail::Callable(signature) = detail(&checked, name) else {
            panic!()
        };
        let ty = &signature.parameters[0].ty;
        let text = hgl_analyser::canonical::canonical(&checked.program, ty).unwrap();
        assert!(text.ends_with(suffix), "{text}");
        let reflected = ty.reflected_spelling(&checked.program);
        assert!(reflected.ends_with(suffix), "{reflected}");
    }
    let Detail::Callable(prices) = detail(&checked, "prices") else {
        panic!()
    };
    let Type::Atomic(payload) = &prices.parameters[0].ty else {
        panic!()
    };
    let ty = Type::Nullable(payload.clone());
    assert_eq!(ty.to_string(), "Item? with key {.z}");
    assert!(
        hgl_analyser::canonical::canonical(&checked.program, &ty)
            .unwrap()
            .ends_with("Item? with key {.z}")
    );
}

#[test]
fn subscription_parts_belong_to_the_service_and_not_its_clients() {
    let checked = module(concat!(
        "struct Bond { id: str }\n",
        "abstract struct Instrument { id: str }\n",
        "struct Share : Instrument { size: i64 }\n",
        "subscribe by_id(x: atomic<Instrument> with key {.id}) -> i64\n",
        "fn derived(x: atomic<Share>) -> i64 => by_id(x)\n",
        "subscribe prices(x: atomic<Bond> with key {.id}) -> i64\n",
        "subscribe actual<T>(x: atomic<T> with key {.id}) -> i64\n",
        "fn callback(f: fn(x: atomic<Bond>) -> i64, b: atomic<Bond>) -> i64 => f(x: b)\n",
        "fn passed(b: atomic<Bond>) -> i64 => callback(prices, b)\n",
        "fn inferred(b: atomic<Bond>) -> i64 => actual(b)\n",
        "fn wired() -> i64 => prices(Bond(id: \"a\"))\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    let checked = module("subscribe bad(x: str with key {type}) -> i64\n");
    assert_eq!(checked.findings.len(), 1, "{}", checked.report);
    assert_eq!(checked.findings[0].code, "type/key.form");
}

#[test]
fn overridden_key_parts_leave_other_positions_free_to_infer() {
    let checked = module(concat!(
        "struct Bond { id: str }\n",
        "const fn keep<T>(x: set<tuple<T with key {.id}, T>>) -> set<tuple<T with key {.id}, T>> => x\n",
        "const fn use_both(x: set<tuple<Bond with key {.id}, Bond with key {type}>>) -> i64 {\n",
        "    let kept = keep(x)\n",
        "    return 1\n",
        "}\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

#[test]
fn explicit_parts_do_not_hide_a_nullable_argument() {
    let checked = module(concat!(
        "struct Bond { id: str }\n",
        "struct Bag<T> { items: set<T with key {.id}> }\n",
        "fn bad(x: Bag<Bond?>) {}\n",
    ));
    assert!(
        checked
            .findings
            .iter()
            .any(|f| f.code == "type/nullable.key"),
        "{}",
        checked.report
    );
}

#[test]
fn subscription_selector_reports_the_failed_step() {
    let line = "subscribe prices(x: atomic<Bond> with key {.id.length}) -> i64";
    let checked = module(&format!("struct Bond {{ id: str }}\n{line}\n"));
    let column = line.find("length").unwrap() + 1;
    assert!(
        checked
            .findings
            .iter()
            .any(|f| f.code == "type/key.form" && f.at == format!("m.hgl:3:{column}")),
        "{}",
        checked.report
    );
}

/// TYPE-25.8, MESH-1: a mesh and a service share this binder rule.
#[test]
fn service_and_mesh_calls_erase_parts_unused_by_the_key() {
    use hgl_analyser::Argument;
    use hgl_analyser::hir::{ExprKind, walk_statements};
    for (declared, result) in [
        ("subscribe seen<K>(x: atomic<K>) -> i64", "i64"),
        (
            "mesh seen<K>(x: atomic<K>) -> result<i64, error>",
            "result<i64, error>",
        ),
    ] {
        let checked = module(&format!(
            "struct Bond {{ id: str }}\n{declared}\n\
             fn client(b: atomic<Bond>) -> {result} => seen<Bond with key {{.id}}>(b)\n"
        ));
        assert_eq!(checked.summary(), NONE, "{}", checked.report);
        let mut seen = false;
        walk_statements(&common::body(&checked, "client").statements, &mut |expr| {
            if let ExprKind::Call { callee, .. } = &expr.kind
                && let [Argument::Type(ty)] = callee.generics()
            {
                assert_eq!(ty.to_string(), "Bond");
                seen = true;
            }
        });
        assert!(seen, "{declared}");
    }
}

/// TYPE-1 checks a concrete descendant even inside another widened key.
#[test]
fn nested_widened_keys() {
    let checked = module(
        r#"abstract struct Node { id: str }
struct Leaf : Node { rate: f64 }
struct Branch : Node { child: atomic<Node?> = null }
const fn bad() -> set<Node> =>
    {Branch(id: "b", child: Leaf(id: "l", rate: 1.5)),}
const fn direct() -> set<Node> =>
    {Leaf(id: "l", rate: 1.5),}
const fn book() -> dict<Node, i64> =>
    {Branch(id: "b", child: Leaf(id: "l", rate: 1.5)): 1}
const fn good() -> set<Node> => {Branch(id: "b"),}
"#,
    );
    let failures: Vec<_> = checked
        .findings
        .iter()
        .filter(|f| f.code == "type/key.unstable")
        .map(|f| f.primary.as_str())
        .collect();
    assert_eq!(
        failures, [r#"Leaf(id: "l", rate: 1.5)"#; 3],
        "{}",
        checked.report
    );
}

/// TYPE-1, GEN-10c: a constant argument selects the type of an indexed field,
/// so it can put an `f64` in the key of the struct that passes it on (#3428).
#[test]
fn a_constant_argument_selects_the_type_of_a_key() {
    common::marked(&[(
        "m.hgl",
        r#"module m
struct Pick<const k: i64, ...Ts> { value: Ts[k] }
struct Bag<const k: i64> { items: set<Pick<k, i64, f64>> }
struct Book<const k: i64> { items: dict<Pick<k, i64, f64>, i64> }
struct Shelf<const k: i64> { bag: Bag<k>
    book: Book<k> }
fn bad_bag(x: Bag<1>) {} #! type/key.unstable TYPE-1
fn bad_book(x: Book<1>) {} #! type/key.unstable TYPE-1
fn bad_shelf(x: Shelf<1>) {} #! type/key.unstable TYPE-1
fn good(x: Bag<0>, y: Book<0>, z: Shelf<0>) {}
"#,
    )]);
}

/// TYPE-1, GEN-10c: two applications of one struct in a key are two where
/// they select two fields, whatever stands before the selecting argument and
/// with a type parameter still free (#3429).
#[test]
fn each_selected_member_of_a_tuple_key_is_checked() {
    common::marked(&[(
        "m.hgl",
        r#"module m
struct Pick<...Ts, const k: i64, const n: i64> { value: Ts[k] }
struct Free<...Ts, U, const k: i64> { value: Ts[k]
    other: list<U> }
struct Held<T> { value: T }
struct Nested<...Ts, const k: i64> { value: Ts[k] }
struct Through<const k: i64> { inner: Nested<Pick<i64, f64, k, 7>, str, 0> }
fn last(x: set<tuple<Pick<i64, f64, 0, 7>, Pick<i64, f64, 1, 7>>>) {} #! type/key.unstable TYPE-1
fn first(x: set<tuple<Pick<i64, f64, 1, 7>, Pick<i64, f64, 0, 7>>>) {} #! type/key.unstable TYPE-1
fn whole(x: set<tuple<Pick<i64, f64, 0, 7>, Pick<i64, f64, 0, 8>>>) {}
fn open_last<U>(x: set<tuple<Free<i64, f64, U, 0>, Free<i64, f64, U, 1>>>, y: Held<U>) {} #! type/key.unstable TYPE-1
fn open_first<U>(x: set<tuple<Free<i64, f64, U, 1>, Free<i64, f64, U, 0>>>, y: Held<U>) {} #! type/key.unstable TYPE-1
fn open_whole<U>(x: set<tuple<Free<i64, f64, U, 0>, Free<i64, str, U, 1>>>, y: Held<U>) {}
fn through(x: set<tuple<Through<0>, Through<1>>>) {} #! type/key.unstable TYPE-1
fn through_whole(x: set<tuple<Through<0>, Through<0>>>) {}
"#,
    )]);
}

/// GEN-2b.8, TYPE-25.8: a struct whose field is a `set<T>` has T in a key, so
/// it gives the parts that a plain argument left open, in either order. One
/// with no such field is the plain struct, from a function and an operator
/// (#4432).
#[test]
fn a_struct_holding_a_key_decides_its_parts() {
    let checked = module(concat!(
        "struct Bond { id: str\n rate: f64 }\n",
        "struct Bucket<T> { items: set<T> }\n",
        "struct Box<T> { value: T }\n",
        "const fn keep_tuple<T>(x: tuple<T, Bucket<T>>) -> Bucket<T> => x[1]\n",
        "const fn keep_args<T>(a: T, b: Bucket<T>) -> Bucket<T> => b\n",
        "const fn keep_swapped<T>(b: Bucket<T>, a: T) -> Bucket<T> => b\n",
        "const fn wrap_fallback<T>(items: set<T>, fallback: T) -> Box<T> => Box(value: fallback)\n",
        "const fn keep_nullable<T>(a: T, b: Bucket<T>?) -> i64 => 1\n",
        "operator op_tag<U, T>(tag: U, items: set<T>, fallback: T) -> Box<T>\n",
        "impl const fn op_tag<U, T>(tag: U, items: set<T>, fallback: T) -> Box<T> => Box(value: fallback)\n",
        "operator op_pack<...Ts>(items: set<tuple<...Ts>>) -> Box<tuple<...Ts>>\n",
        "native impl const fn op_pack<...Ts>(items: set<tuple<...Ts>>) -> Box<tuple<...Ts>>\n",
        "const fn grouped(items: set<tuple<Bond with key {.id}, i64>>) -> Box<tuple<Bond, i64>> => op_pack<Bond with key {.id}, i64>(items)\n",
        "struct Named<T> { id: str\n items: set<T> }\n",
        "const fn inner<T>(a: T, b: set<Named<T> with key {.id}>) -> i64 => 1\n",
        "operator op_keep<T>(a: T, b: Bucket<T>) -> Bucket<T>\n",
        "impl const fn op_keep<T>(a: T, b: Bucket<T>) -> Bucket<T> => b\n",
        "operator op_swapped<T>(b: Bucket<T>, a: T) -> Bucket<T>\n",
        "impl const fn op_swapped<T>(b: Bucket<T>, a: T) -> Bucket<T> => b\n",
        "operator op_wrap<T>(items: set<T>, fallback: T) -> Box<T>\n",
        "impl const fn op_wrap<T>(items: set<T>, fallback: T) -> Box<T> => Box(value: fallback)\n",
        "const fn uses(bond: Bond, b: Bucket<Bond with key {.id}>, items: set<Bond with key {.id}>) {\n",
        "    let r1 = keep_tuple((bond, b))\n",
        "    let r2 = keep_args(bond, b)\n",
        "    let r3 = keep_swapped(b, bond)\n",
        "    let r4 = op_keep(bond, b)\n",
        "    let r5 = op_swapped(b, bond)\n",
        "    let r6 = wrap_fallback(items, bond)\n",
        "    let r7 = op_wrap(items, bond)\n",
        "    let r8 = op_wrap<Bond with key {.id}>(items, bond)\n",
        "    let r9 = keep_nullable(bond, b)\n",
        "}\n",
        "const fn placed(bond: Bond, items: set<Bond with key {.id}>) -> Box<Bond> => wrap_fallback(items, bond)\n",
        "const fn tagged(bond: Bond, items: set<Bond with key {.id}>) -> Box<Bond> => op_tag<i64>(1, items, bond)\n",
        "const fn nested(bond: Bond, b: set<Named<Bond with key {.id}> with key {.id}>) -> i64 => inner(bond, b)\n",
        "const fn op_placed(bond: Bond, items: set<Bond with key {.id}>) -> Box<Bond> => op_wrap(items, bond)\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    let bucket = "Bucket<Bond with key {.id}>";
    let expected = [
        bucket,
        bucket,
        bucket,
        bucket,
        bucket,
        "Box<Bond>",
        "Box<Bond>",
        "Box<Bond>",
        "i64",
    ];
    let expected: Vec<String> = (1..)
        .zip(expected)
        .map(|(index, ty)| format!("r{index}: {ty}"))
        .collect();
    assert_eq!(common::locals(&checked, "uses")[3..], expected);
}

/// TYPE-25.7, GEN-2b.8: a call in the body of a candidate or of a function
/// gives its callee the key that the instance has, through two helpers, for a
/// struct and for a type argument that the body writes (#4552).
#[test]
fn a_helper_of_an_instance_keeps_the_parts_of_its_key() {
    let checked = module(concat!(
        "struct Bond { id: str\n rate: f64 }\n",
        "struct Bucket<T> { items: set<T> }\n",
        "struct Box<T> { value: T }\n",
        "const fn marked<T>(items: set<T>) -> dict<T, bool> {\n",
        "    var held: dict<T, bool> = {:}\n",
        "    for x in items { held[x] = true }\n",
        "    return held\n",
        "}\n",
        "const fn counted<T>(items: set<T>) -> i64 => len(marked(items))\n",
        "const fn bucket_of<T>(items: set<T>) -> Bucket<T> => Bucket(items: items)\n",
        "const fn boxed<T>(value: T) -> Box<T> => Box<T>(value: value)\n",
        "operator joined<T>(lhs: T, rhs: T) -> T\n",
        "impl const fn joined<T>(lhs: set<T>, rhs: set<T>) -> set<T> {\n",
        "    let held = marked(lhs)\n",
        "    let count = counted(rhs)\n",
        "    let written = marked<T>(rhs)\n",
        "    let bucket = bucket_of(lhs)\n",
        "    for x in lhs { let one = boxed(x) }\n",
        "    return rhs\n",
        "}\n",
        "const fn outer<T>(items: set<T>) -> i64 => counted(items)\n",
        "const fn by_operator(a: set<Bond with key {.id}>, b: set<Bond with key {.id}>) -> set<Bond with key {.id}> => joined(a, b)\n",
        "const fn by_function(a: set<Bond with key {.id}>) -> i64 => outer(a)\n",
        "const fn in_tuple(a: set<tuple<str, Bond with key {.id}>>) -> i64 => outer(a)\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// TYPE-25.7, FN-19: a body that gives its pack on is read again with the types
/// of its instance. A `list<T>` there has no parts of a key, so a callee that
/// takes its key from one has the T that the declaration gives it (#4552).
#[test]
fn a_list_of_keys_gives_a_helper_the_key_of_the_instance() {
    let checked = module(concat!(
        "struct Bond { id: str\n rate: f64 }\n",
        "const fn none_like<K>() -> list<K> => []\n",
        "const fn empty_like<K>(like: list<K>) -> dict<K, bool> {\n",
        "    var held: dict<K, bool> = {:}\n",
        "    return held\n",
        "}\n",
        "const fn spread_like<K, ...As>(like: list<K>, args: ...As) -> dict<K, bool> {\n",
        "    var held: dict<K, bool> = {:}\n",
        "    return held\n",
        "}\n",
        "const fn spread_count<K, ...As>(held: dict<K, bool>, args: ...As) -> i64 => len(held)\n",
        "const fn spread_inside<K, ...As>(like: list<K>, args: ...As) -> i64 {\n",
        "    var held: dict<K, bool> = {:}\n",
        "    return len(held)\n",
        "}\n",
        "const fn spread_all<...As>(args: ...As) -> i64 => 1\n",
        "operator kept<T, ...As>(items: set<T>, args: ...As) -> i64\n",
        "impl const fn kept<T, ...As>(items: set<T>, args: ...As) -> i64 {\n",
        "    let direct = empty_like(none_like<T>())\n",
        "    let spread = spread_like(none_like<T>(), ...args)\n",
        "    let ordinary = spread_count(empty_like(none_like<T>()), ...args)\n",
        "    let nested = spread_count(spread_like(none_like<T>(), ...args), ...args)\n",
        "    let inside = spread_inside(none_like<T>(), ...args)\n",
        "    let packed = spread_all(spread_inside(none_like<T>(), ...args), ...args)\n",
        "    return len(direct) + len(spread) + ordinary + nested + inside + packed\n",
        "}\n",
        "const fn uses(a: set<Bond with key {.id}>) -> i64 => kept(a, 1, \"x\")\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// TYPE-25.7, CTRL-12: each pass of a loop over fields reads the call with the
/// type of its field, so the key of one pass is not given to another (#4552).
#[test]
fn each_field_gives_a_helper_its_own_type() {
    let checked = module(concat!(
        "struct Bond { id: str\n rate: f64 }\n",
        "struct Before<T> { first: list<T>\n second: list<i64> }\n",
        "struct After<T> { first: list<i64>\n second: list<T> }\n",
        "const fn none_like<K>() -> list<K> => []\n",
        "const fn spread_size<K, ...As>(like: list<K>, args: ...As) -> i64 => len(like)\n",
        "const fn before<T, ...As>(items: set<T>, args: ...As) -> i64 {\n",
        "    let row = Before<T>(first: none_like<T>(), second: [1])\n",
        "    var total = 0\n",
        "    for name, value in row { total += spread_size(value, ...args) }\n",
        "    return total\n",
        "}\n",
        "const fn after<T, ...As>(items: set<T>, args: ...As) -> i64 {\n",
        "    let row = After<T>(first: [1], second: none_like<T>())\n",
        "    var total = 0\n",
        "    for name, value in row { total += spread_size(value, ...args) }\n",
        "    return total\n",
        "}\n",
        "const fn uses(a: set<Bond with key {.id}>) -> i64 => before(a, 1) + after(a, 1)\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// TYPE-25.7, GEN-10: a candidate that the instance selects has the key of the
/// written `Ts[k]`, where only the pack brings its parts (#4552).
#[test]
fn a_pack_gives_a_selected_candidate_the_parts_of_its_key() {
    let checked = module(concat!(
        "struct Bond { id: str\n rate: f64 }\n",
        "const fn none_like<K>() -> list<K> => []\n",
        "operator size_by<K>(like: list<K>) -> i64\n",
        "impl const fn size_by<K>(like: list<K>) -> i64 {\n",
        "    var held: dict<K, bool> = {:}\n",
        "    return len(held)\n",
        "}\n",
        "impl const fn size_by(like: list<i64>) -> i64 => 1\n",
        "const fn member<const k: i64, ...Ts>(items: set<Ts[k]>) -> i64 => size_by<Ts[k]>(none_like<Ts[k]>())\n",
        "const fn uses(a: set<Bond with key {.id}>) -> i64 => member<0, Bond with key {.id}, i64>(a)\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// COLL-8, COLL-9, MAP-3, TYPE-25: core's own candidates call helpers with the
/// key of their arguments (#4552).
#[test]
fn core_joins_collections_by_the_parts_of_their_key() {
    let checked = module(concat!(
        "struct Bond { id: str\n rate: f64 }\n",
        "const fn total(x: i64, y: i64) -> i64 => x + y\n",
        "const fn sum(a: set<Bond with key {.id}>, b: set<Bond with key {.id}>) -> set<Bond with key {.id}> => a + b\n",
        "const fn rest(a: set<Bond with key {.id}>, b: set<Bond with key {.id}>) -> set<Bond with key {.id}> => a - b\n",
        "const fn mapped(a: dict<Bond with key {.id}, i64>, b: dict<Bond with key {.id}, i64>) -> dict<Bond with key {.id}, i64> => map(total, a, b)\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// TYPE-1, TYPE-25.7: a helper that makes a key of a type that came without
/// parts is still rejected where the call makes the instance.
#[test]
fn a_helper_given_a_whole_struct_still_rejects_its_key() {
    let checked = module(concat!(
        "struct Bond { id: str\n rate: f64 }\n",
        "const fn counted<T>(items: list<T>) -> i64 {\n",
        "    var held: dict<T, bool> = {:}\n",
        "    for x in items { held[x] = true }\n",
        "    return len(held)\n",
        "}\n",
        "operator size_of<T>(items: list<T>) -> i64\n",
        "impl const fn size_of<T>(items: list<T>) -> i64 => counted(items)\n",
        "const fn wrong(a: list<Bond>) -> i64 => size_of(a)\n",
    ));
    assert_eq!(checked.findings.len(), 1, "{}", checked.report);
    assert_eq!(checked.findings[0].code, "type/key.unstable");
}

/// GEN-2b.8: a type argument that the call writes leaves no parts open, for a
/// key inside a struct too.
#[test]
fn a_written_argument_fixes_the_key_of_a_struct() {
    let checked = module(concat!(
        "struct Share { id: str }\n",
        "struct Bucket<T> { items: set<T> }\n",
        "const fn keep_args<T>(a: T, b: Bucket<T>) -> i64 => 1\n",
        "const fn wrong(s: Share, b: Bucket<Share with key {.id}>) -> i64 => keep_args<Share>(s, b)\n",
    ));
    assert_eq!(checked.findings.len(), 1, "{}", checked.report);
    assert_eq!(checked.findings[0].code, "type/type.mismatch");
}

/// GEN-1a.3, GEN-5c.5, TYPE-25.3: a listed set whose key names a field that
/// the type does not have is no type, and leaves the list to select (#4432).
#[test]
fn an_impossible_key_is_no_listed_result() {
    let checked = module(concat!(
        "struct Plain { name: str }\n",
        "operator view_of<T, O>(x: T) -> O requires O in {set<T with key {.id}>, list<T>}\n",
        "native impl const fn view_of<T>(x: T) -> set<T with key {.id}>\n",
        "native impl const fn view_of<T>(x: T) -> list<T>\n",
        "const fn plain(p: Plain) { let view = view_of<Plain>(p) }\n",
        "const fn number() { let view = view_of<i64>(1) }\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    for (function, local) in [
        ("plain", "view: list<Plain>"),
        ("number", "view: list<i64>"),
    ] {
        let locals = common::locals(&checked, function);
        assert_eq!(locals.last().map(String::as_str), Some(local));
    }
}

/// The generic arguments of each service that `statements` calls or gives as
/// a function, with its name.
fn services_used(
    checked: &Checked,
    statements: &[hgl_analyser::hir::Stmt],
) -> Vec<(String, String)> {
    use hgl_analyser::hir::{ExprKind, walk_statements};
    let mut found = Vec::new();
    walk_statements(statements, &mut |value| {
        let callee = match &value.kind {
            ExprKind::Call { callee, .. } => callee,
            ExprKind::StaticCallable(callee) => callee.as_ref(),
            _ => return,
        };
        if let Some((module, declaration)) = callee.declaration() {
            let name = &checked.program.modules[module].declarations[declaration].name;
            if ["seen", "members", "packed", "grouped"].contains(&name.as_str()) {
                let mut generics: Vec<_> =
                    callee.generics().iter().map(ToString::to_string).collect();
                for pack in callee.type_packs() {
                    // The slot of a pack has no type of its own.
                    let types: Vec<_> = pack.types.iter().map(ToString::to_string).collect();
                    generics[pack.parameter] = types.join(" + ");
                }
                found.push((name.clone(), generics.join(", ")));
            }
        }
    });
    found
}

/// [`services_used`] of the instance that the one call in `outer` makes.
fn services_of_the_call(checked: &Checked) -> Vec<(String, String)> {
    let mut made = None;
    hgl_analyser::hir::walk_statements(&common::body(checked, "outer").statements, &mut |value| {
        if let hgl_analyser::hir::ExprKind::Call { callee, .. } = &value.kind {
            made = Some(callee.clone());
        }
    });
    let callee = made.expect("`outer` makes a call");
    let inputs = hgl_analyser::InstanceInputs {
        type_packs: callee.type_packs(),
        ..hgl_analyser::InstanceInputs::default()
    };
    let declaration = callee.declaration().expect("a declared function");
    let generics = callee.generics();
    let (_, body) = common::instance(&checked.program, declaration, generics, &[], inputs)
        .expect("the instance is made");
    services_used(checked, &body.statements)
}

/// TYPE-25.8, SVC-3a, SVC-3b: a service given as a function, or used by an
/// instance of a generic body, is the instance that a plain call of it is. A
/// service with its parameter in a collection's key keeps the parts (#4041).
#[test]
fn a_service_given_as_a_function_drops_the_parts_it_does_not_use() {
    let checked = module(concat!(
        "struct Bond { id: str }\n",
        "subscribe seen<K>(x: atomic<K>) -> i64\n",
        "subscribe members<K>(x: atomic<set<K>>) -> i64\n",
        "fn callback(f: fn(x: atomic<Bond>) -> i64, b: atomic<Bond>) -> i64 => f(x: b)\n",
        "fn over(f: fn(x: atomic<set<Bond with key {.id}>>) -> i64, b: atomic<set<Bond with key {.id}>>) -> i64 => f(x: b)\n",
        "fn plain(b: atomic<Bond>) -> i64 => callback(seen<Bond>, b)\n",
        "fn keyed(b: atomic<Bond>) -> i64 => callback(seen<Bond with key {.id}>, b)\n",
        "fn held(b: atomic<set<Bond with key {.id}>>) -> i64 => over(members<Bond with key {.id}>, b)\n",
        "fn both<K>(all: atomic<set<K>>, x: atomic<K>) -> i64 {\n",
        "    let count = members<K>(all)\n",
        "    return seen<K>(x)\n",
        "}\n",
        "fn outer(all: atomic<set<Bond with key {.id}>>, x: atomic<Bond>) -> i64 => both(all, x)\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    let used = |name: &str| services_used(&checked, &common::body(&checked, name).statements);
    let seen = ("seen".to_string(), "Bond".to_string());
    let members = ("members".to_string(), "Bond with key {.id}".to_string());
    assert_eq!(used("plain"), std::slice::from_ref(&seen));
    assert_eq!(used("keyed"), std::slice::from_ref(&seen));
    assert_eq!(used("held"), std::slice::from_ref(&members));
    assert_eq!(services_of_the_call(&checked), [members, seen]);
}

/// TYPE-25.8, GEN-10: a service that a generic body gives its pack, or one
/// type of it, is that of a plain call too, once the pack is expanded.
#[test]
fn a_service_given_a_pack_keeps_the_parts_it_uses() {
    let checked = module(concat!(
        "struct Bond { id: str }\n",
        "subscribe members<K>(x: atomic<set<K>>) -> i64\n",
        "feed packed<...Ks>() -> tuple<...Ks>\n",
        "feed grouped<...Ks>() -> set<tuple<...Ks>>\n",
        "fn wrapped<const k: i64, ...Ts>(all: atomic<set<Ts[k]>>) -> tuple<...Ts> {\n",
        "    let count = members<Ts[k]>(all)\n",
        "    let group = grouped<...Ts>()\n",
        "    let one = grouped<Ts[k], i64>()\n",
        "    let lists = grouped<...list<Ts>>()\n",
        "    return packed<...Ts>()\n",
        "}\n",
        "fn outer(all: atomic<set<Bond with key {.id}>>) -> tuple<Bond, i64> => wrapped<0, Bond with key {.id}, i64>(all)\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    let keyed = "Bond with key {.id}";
    let expected = [
        ("members", keyed.to_string()),
        ("grouped", format!("{keyed} + i64")),
        ("grouped", format!("{keyed} + i64")),
        ("grouped", format!("list<{keyed}> + list<i64>")),
        ("packed", "Bond + i64".to_string()),
    ]
    .map(|(name, generics)| (name.to_string(), generics));
    assert_eq!(services_of_the_call(&checked), expected);
}

/// GEN-13, TYPE-1: an open application past the size bound is reported, and
/// is not taken for a stable key where another of its struct comes first.
#[test]
fn a_large_open_key_is_reported_in_either_order() {
    let types = vec!["i64"; 5_000].join(", ");
    let large = format!("Free<{types}, f64, U, 5000>");
    let checked = module(&format!(
        "struct Free<...Ts, U, const k: i64> {{ value: Ts[k]\n other: list<U> }}\n\
         fn last<U>(x: set<tuple<Free<i64, U, 0>, {large}>>, y: list<U>) {{}}\n\
         fn first<U>(x: set<tuple<{large}, Free<i64, U, 0>>>, y: list<U>) {{}}\n"
    ));
    for line in [4, 5] {
        assert!(
            checked.findings.iter().any(|finding| {
                finding.code == "type/generic.instance_limit"
                    && finding.at.starts_with(&format!("m.hgl:{line}:"))
            }),
            "line {line}: {:?}",
            checked.summary()
        );
    }
}

/// GEN-7s.2, GEN-7p. The call makes the bad instance, and the related
/// label identifies the unstable selector written in its body.
#[test]
fn a_generic_local_key_reports_the_unstable_selector() {
    let text = r#"module m
struct Bond {
    id: str
    rate: f64
}
const fn count<T>(x: T) -> i64 {
    let held: set<T with key {.id, .rate}> = {x,}
    return len(held)
}
const fn bad(x: Bond) -> i64 => count(x)
"#;
    let mut sources = hgl_source::SourceMap::new();
    let mut diagnostics = hgl_diagnostics::Diagnostics::new();
    let files = common::files_with_core(&mut sources, &[("m.hgl", text)], &mut diagnostics);
    hgl_analyser::analyse(&files, &mut diagnostics);
    let [error] = diagnostics.as_slice() else {
        panic!("{diagnostics:?}");
    };
    assert_eq!(error.code.as_str(), "key.unstable");
    assert_eq!(
        error.primary.span.start as usize,
        text.rfind("count(x)").unwrap()
    );
    assert!(
        error
            .related
            .iter()
            .any(|label| &text[label.location.span.range()] == ".rate"),
        "{error:?}"
    );
}

/// GEN-7s.1, TYPE-25.3,10. A generic local keeps its selected key
/// when T becomes a struct with an unstable field outside the key.
#[test]
fn a_generic_local_key_can_select_only_the_stable_field() {
    let checked = module(
        r#"struct Bond {
    id: str
    rate: f64
}
const fn count<T>(x: T) -> i64 {
    let held: set<T with key {.id}> = {x,}
    return len(held)
}
test stable_part {
    assert count(Bond(id: "a", rate: 1.5)) == 1
}
"#,
    );
    assert_eq!(checked.front_end_errors, 0, "{}", checked.report);
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}
