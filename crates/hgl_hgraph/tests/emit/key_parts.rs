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
        2,
        "{unit}"
    );
    assert_eq!(unit.matches("::hglrt::given_key<").count(), 1, "{unit}");
}

/// GEN-21a, GEN-21e.2: an atomic of a dictionary's key is one endpoint, so the
/// node that selects an entry by it reads one, for a value and for a parent of
/// an assignment. A struct's own connection is read by its fields.
#[test]
fn an_atomic_key_is_selected_as_one_endpoint() {
    let unit = unit(concat!(
        "struct Tag { id: str }\n",
        "fn whole(book: dict<Bond with key {.id}, i64>, leg: atomic<Bond>) -> i64 => book[leg]\n",
        "fn plain(book: dict<Tag, i64>, leg: atomic<Tag>) -> i64 => book[leg]\n",
        "fn nested(books: dict<Bond with key {.id}, dict<str, i64>>, leg: atomic<Bond>, x: i64) ",
        "-> dict<Bond with key {.id}, dict<str, i64>> {\n",
        "    var next = books\n    next[leg][\"a\"] = x\n    return next\n}\n",
        "fn fields(book: dict<Bond with key {.id}, i64>, leg: Bond) -> i64 => book[leg]\n",
    ));
    // The form that the node of each selection reads the key in.
    let mut keys: Vec<_> = unit
        .split("::hglrt::SelectedEntry<")
        .skip(1)
        .map(|node| {
            let key = second_argument(node);
            key.split_once('<').expect("a form").0
        })
        .collect();
    keys.sort_unstable();
    let one = "::hgraph::TS";
    // `nested` is written twice, the second time with separate designations.
    assert_eq!(keys, ["::hgraph::NativeTSB", one, one, one, one], "{unit}");
}

/// The second of the template arguments that `text` starts with.
fn second_argument(text: &str) -> &str {
    let mut depth = 0;
    let mut commas = text.char_indices().filter_map(|(at, c)| {
        match c {
            '<' => depth += 1,
            '>' => depth -= 1,
            _ => {}
        }
        (c == ',' && depth == 0).then_some(at)
    });
    let from = commas.next().expect("a second argument");
    let to = commas.next().expect("a third argument");
    text[from + 1..to].trim_start()
}

/// MAP-2, MAP-4, MAP-5: a split set gives its members' key to the child as a
/// split dictionary does, and a join asks it for the value it holds.
#[test]
fn a_split_set_gives_the_key_of_its_members() {
    let unit = unit(concat!(
        "fn rate(key: Bond, what: Bond, b: i64) -> f64 { when all_valid(key) { return key.rate } }\n",
        "fn rates(held: set<Bond with key {.id}>, b: dict<Bond with key {.id}, i64>) ",
        "-> dict<Bond with key {.id}, f64> => map(rate, held, b)\n",
        "fn own(key: Bond, what: Bond) -> f64 { when all_valid(key) { return key.rate } }\n",
        "fn owns(held: set<Bond with key {.id}>) -> dict<Bond with key {.id}, f64> => map(own, held)\n",
    ));
    for (written, count) in [
        (
            "::hglrt::first_split_members<::hgraph::TSS<::hglrt::keyed<",
            1,
        ),
        ("::hglrt::first_split_keys(", 1),
        ("::hglrt::map_members<::hgraph::TSD<::hglrt::keyed<", 2),
        ("::hglrt::given_key<", 2),
    ] {
        assert_eq!(unit.matches(written).count(), count, "{written}\n{unit}");
    }
}

/// MAP-2, TYPE-25: the copy that a split dictionary's children read takes the
/// keys inside an entry, at any depth, and through a `result`, a nullable and a
/// tuple in a key (TYPE-25.9). A value without such a key keeps the plain copy.
#[test]
fn a_split_dictionary_takes_the_keys_inside_its_entries() {
    let unit = unit(concat!(
        "struct Basket { id: str\n    items: set<Bond with key {.id}> }\n",
        "fn ids(what: Basket) -> str { when valid(what.id) { return what.id } }\n",
        "fn same(x: i64) -> i64 { when valid(x) { return x } }\n",
        "fn held(books: dict<str, Basket>) -> dict<str, str> => map(ids, books)\n",
        "fn plain(book: dict<str, i64>) -> dict<str, i64> => map(same, book)\n",
        "fn sizes(what: set<result<Bond with key {.id}, Bond with key {.id}>>) -> i64 ",
        "{ when valid(what) { return len(what) } }\n",
        "fn results(books: dict<str, set<result<Bond with key {.id}, Bond with key {.id}>>>) ",
        "-> dict<str, i64> => map(sizes, books)\n",
        "fn pairs(what: set<tuple<str, Bond? with key {.id}>>) -> i64 ",
        "{ when valid(what) { return len(what) } }\n",
        "fn paired(books: dict<str, set<tuple<str, Bond? with key {.id}>>>) ",
        "-> dict<str, i64> => map(pairs, books)\n",
    ));
    assert_eq!(
        unit.matches("::hglrt::map_keyed_split<::hgraph::TSD<::hgraph::Str, ")
            .count(),
        3,
        "{unit}"
    );
    assert_eq!(unit.matches("::hglrt::map_split(").count(), 1, "{unit}");
}

/// MAP-5, TYPE-25: a join asks its split arguments for the value of a key that
/// has a selected key in it, a set or a struct with one, though the key names no
/// parts itself. The callback reads such a key by its own form.
#[test]
fn a_join_chooses_among_keys_that_hold_selected_keys() {
    let unit = unit(concat!(
        "struct Basket { id: str\n    items: set<Bond with key {.id}> }\n",
        "fn sized(key: set<Bond with key {.id}>, a: i64, b: i64) -> i64 { when valid(key) { return len(key) } }\n",
        "fn sizes(a: dict<set<Bond with key {.id}>, i64>, b: dict<set<Bond with key {.id}>, i64>) ",
        "-> dict<set<Bond with key {.id}>, i64> => map(sized, a, b)\n",
        "fn total(a: i64, b: i64) -> i64 { when { return a + b } }\n",
        "fn totals(a: dict<Basket, i64>, b: dict<Basket, i64>) -> dict<Basket, i64> => map(total, a, b)\n",
        "fn plain(a: dict<set<i64>, i64>, b: dict<set<i64>, i64>) -> dict<set<i64>, i64> => map(total, a, b)\n",
    ));
    for (written, count) in [
        ("::hglrt::joined_map_keys(", 3),
        ("::hglrt::first_split_keys(", 4),
        ("::hglrt::given_key<", 0),
    ] {
        assert_eq!(unit.matches(written).count(), count, "{written}\n{unit}");
    }
}

/// MAP-5, TYPE-3, TYPE-25: the same of an abstract struct in the key where a
/// struct that it can be has a selected key in it. One without such a struct
/// keeps the plain join. A generic one can have it by its argument.
#[test]
fn a_join_asks_what_an_abstract_key_can_hold() {
    let unit = unit(concat!(
        "abstract struct Holder { id: str }\n",
        "abstract struct Bin : Holder {}\n",
        "struct Tray : Bin { items: set<Bond with key {.id}> }\n",
        "abstract struct Label { id: str }\n",
        "struct Tag : Label { size: i64 }\n",
        "struct Crate { what: Holder }\n",
        "struct Named { what: Label }\n",
        "abstract struct Cargo { id: str }\n",
        "struct Packed<T> : Cargo { payload: T }\n",
        "struct Parcel { what: Cargo }\n",
        "fn total(a: i64, b: i64) -> i64 { when { return a + b } }\n",
        "fn held(a: dict<Crate, i64>, b: dict<Crate, i64>) -> dict<Crate, i64> => map(total, a, b)\n",
        "fn plain(a: dict<Named, i64>, b: dict<Named, i64>) -> dict<Named, i64> => map(total, a, b)\n",
        "fn sent(a: dict<Parcel, i64>, b: dict<Parcel, i64>) -> dict<Parcel, i64> => map(total, a, b)\n",
    ));
    for (written, count) in [
        ("::hglrt::joined_map_keys(", 3),
        ("::hglrt::first_split_keys(", 4),
    ] {
        assert_eq!(unit.matches(written).count(), count, "{written}\n{unit}");
    }
}
