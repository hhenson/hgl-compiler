//! A set and a dictionary whose key goes by parts of a struct (TYPE-25).

use super::emit_with;

const TYPES: &str = concat!(
    "module m\n",
    "abstract struct Asset { id: str }\n",
    "struct Bond : Asset { rate: f64 }\n",
    "struct Leg { size: i64\n    what: Bond?\n    note: f64 }\n",
);

fn unit(body: &str) -> String {
    let emitted = emit_with(
        &[("m.hgl", &format!("{TYPES}{body}"))],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(emitted.reported, [] as [&str; 0]);
    let files = emitted.output.files.iter();
    files.map(|file| file.text.as_str()).collect()
}

/// TYPE-25.1,2,9,10: each part is written by the place of its fields, the
/// inherited ones first, and what holds a struct in a key is walked to it.
#[test]
fn a_key_names_its_parts_by_place() {
    let unit = unit(concat!(
        "const fn actual(held: set<Asset with key {.id, type}>) -> i64 => len(held)\n",
        "const fn deep(held: set<Leg with key {.what.id}>) -> i64 => len(held)\n",
        "const fn placed(held: dict<tuple<str, list<Bond? with key {.id}>>, i64>) -> i64 => len(held)\n",
    ));
    for written in [
        "::hglrt::key_by::parts<true, ::hglrt::key_by::path<0>>>>",
        "::hglrt::key_by::parts<false, ::hglrt::key_by::path<1, 0>>>>",
        "::hglrt::key_by::each<::hglrt::key_by::whole, ::hglrt::key_by::inside<\
         ::hglrt::key_by::inside<::hglrt::key_by::parts<false, ::hglrt::key_by::path<0>>>>>>",
    ] {
        assert!(unit.contains(written), "{written} in\n{unit}");
    }
}

/// TYPE-25.7: a loop binds the plain value, so that a field of it is read.
#[test]
fn a_loop_binds_the_value_without_its_key() {
    let unit = unit(concat!(
        "const fn rates(held: set<Bond with key {.id}>) -> f64 {\n",
        "    var total = 0.0\n    for bond in held { total += bond.rate }\n    return total\n}\n",
        "const fn all(book: dict<Bond with key {.id}, f64>) -> f64 {\n",
        "    var total = 0.0\n    for bond, n in book { total += bond.rate * n }\n    return total\n}\n",
    ));
    assert_eq!(unit.matches(": ::hglrt::plain_keys(").count(), 2, "{unit}");
}

/// MAP-5, MAP-9: a joined map with such a key asks the split arguments, as they
/// are given, for the value, and the callback has the plain one.
#[test]
fn a_joined_map_takes_the_first_arguments_key() {
    let unit = unit(concat!(
        "fn rate(key: Bond, a: i64, b: i64) -> f64 { when all_valid(key) { return key.rate } }\n",
        "fn rates(a: dict<Bond with key {.id}, i64>, b: dict<Bond with key {.id}, i64>) ",
        "-> dict<Bond with key {.id}, f64> => map(rate, a, b)\n",
        "fn plain(key: str, a: i64, b: i64) -> i64 { when { return a + b } }\n",
        "fn sums(a: dict<str, i64>, b: dict<str, i64>) -> dict<str, i64> => map(plain, a, b)\n",
    ));
    assert_eq!(
        unit.matches("::hglrt::joined_map_keys(").count(),
        2,
        "{unit}"
    );
    assert_eq!(
        unit.matches("::hglrt::first_split_keys(").count(),
        1,
        "{unit}"
    );
    assert_eq!(unit.matches("::hglrt::given_key<").count(), 1, "{unit}");
}
