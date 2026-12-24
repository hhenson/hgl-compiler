// Unit tests of the temporal form of a set and of a dictionary (keyed.h), on
// nodes written by hand as the compiler writes them, with hgraph's front end
// for generated code alone, each run in an hgraph graph in simulation. A
// writer publishes what its command says, and a reader, which requires
// nothing valid, keeps what it saw in each evaluation in a list of the
// test's.
#include "core_nodes.h"

#include <hglrt/keyed.h>

#include <doctest/doctest.h>
#include <hgraph/types/generated.h>

#include <chrono>
#include <optional>
#include <string>
#include <string_view>
#include <tuple>
#include <type_traits>
#include <utility>
#include <variant>
#include <vector>

namespace {

using hglrt::datetime;
using hglrt::i64;
using hglrt::str;
using hglrt::testing::Dense;
using namespace std::chrono_literals;

using Members = hglrt::set<i64>;
using MembersDelta = hglrt::set_delta<i64>;
using Book = hglrt::dict<str, i64>;
using BookDelta = hglrt::dict_delta<str, i64>;
using MembersSchema = hgraph::TSS<i64>;
using BookSchema = hgraph::TSD<str, hgraph::TS<i64>>;

using hglrt_test::start;

using hglrt_test::replayed;

/// What a reader saw in one evaluation: its time, `valid`, `modified`, the
/// value read whole where it is valid, and the delta where it has one.
template <class Value, class Delta>
struct Seen {
    datetime at;
    bool valid;
    bool modified;
    std::optional<Value> value;
    std::optional<Delta> delta;

    friend bool operator==(const Seen&, const Seen&) = default;
};

template <class E>
auto seen_of(datetime at, const E& endpoint) {
    using Form = hglrt::keyed_form<hglrt::schema_of<E>>;
    using Delta = hglrt::endpoint_delta_t<E>;
    std::optional<typename Form::type> value;
    if (hglrt::fn_valid(endpoint)) {
        value = hglrt::keyed_value(endpoint);
    }
    std::optional<Delta> delta;
    if (const hglrt::result<Delta> checked = hglrt::fn_delta_value_checked(endpoint); checked.has_value()) {
        delta = *checked;
    }
    return Seen<typename Form::type, Delta>{at, hglrt::fn_valid(endpoint), hglrt::fn_modified(endpoint),
                                            std::move(value), std::move(delta)};
}

// ---- A set -----------------------------------------------------------------

std::vector<Seen<Members, MembersDelta>> members_seen;

/// `fn write_members(command: i64) -> set<i64>`: 0 a delta that names no
/// change, 1 `[1]` whole, 2 `[1, 2]` whole, 3 the removal of 9, 4
/// `invalidate(out)`, 5 two deltas, the addition of 2 and 3 and then the
/// removal of 1 and 2, 6 `[]` whole.
struct WriteMembers {
    static constexpr auto name = "test::write_members";

    static void eval(hgraph::In<"command", hgraph::TS<i64>> command, hgraph::Out<MembersSchema> out) {
        switch (command.value()) {
        case 0:
            hglrt::keyed_publish(out, MembersDelta{});
            break;
        case 1:
            hglrt::keyed_publish(out, Members{1});
            break;
        case 2:
            hglrt::keyed_publish(out, Members{1, 2});
            break;
        case 3:
            hglrt::keyed_publish(out, MembersDelta{{}, {9}});
            break;
        case 4:
            hglrt::fn_invalidate(out);
            break;
        case 5:
            hglrt::keyed_publish(out, MembersDelta{{2, 3}, {}});
            hglrt::keyed_publish(out, MembersDelta{{}, {1, 2}});
            break;
        case 6:
            hglrt::keyed_publish(out, Members{});
            break;
        default:
            break;
        }
    }
};

struct ReadMembers {
    static constexpr auto name = "test::read_members";

    static void eval(hgraph::In<"members", MembersSchema, hgraph::InputValidity::Unchecked> members,
                     hgraph::DateTime now) {
        members_seen.push_back(seen_of(now, members));
    }
};

std::vector<Seen<Members, MembersDelta>> watch_members(const Dense<i64>& commands) {
    members_seen.clear();
    (void)hglrt::testing::run([&](hgraph::Wiring& wiring, datetime) {
        hgraph::wire<ReadMembers>(wiring, hgraph::wire<WriteMembers>(wiring, replayed(wiring, commands)));
    });
    return members_seen;
}

TEST_CASE("a set's delta that names no change ticks only where it makes the set valid (TIME-7, END-4)") {
    // TIME-7: "Where a `list<V>`, a dictionary or a set is not valid ... it
    // makes the value valid and empty, and ticks. Where it is valid the delta
    // changes nothing, and is no tick". TIME-3: "An active input's transition
    // to invalid wakes the node", and END-4 empties it.
    CHECK(watch_members(Dense<i64>{0, 0, 4, 0}) ==
          std::vector<Seen<Members, MembersDelta>>{
              {start, true, true, Members{}, MembersDelta{}},
              {start + 2us, false, false, std::nullopt, std::nullopt},
              {start + 3us, true, true, Members{}, MembersDelta{}},
          });
}

TEST_CASE("a set given the members it holds, or a removal of what it does not hold, is no tick (TIME-7)") {
    CHECK(watch_members(Dense<i64>{1, 1, 3, 2, 2}) ==
          std::vector<Seen<Members, MembersDelta>>{
              {start, true, true, Members{1}, MembersDelta{{1}, {}}},
              {start + 3us, true, true, Members{1, 2}, MembersDelta{{2}, {}}},
          });
}

TEST_CASE("a set given whole replaces its members, and an empty one empties it (TIME-7)") {
    CHECK(watch_members(Dense<i64>{2, 1, 6, 6}) ==
          std::vector<Seen<Members, MembersDelta>>{
              {start, true, true, Members{1, 2}, MembersDelta{{1, 2}, {}}},
              {start + 1us, true, true, Members{1}, MembersDelta{{}, {2}}},
              {start + 2us, true, true, Members{}, MembersDelta{{}, {1}}},
          });
}

TEST_CASE("two deltas of a set in one evaluation are one change (TIME-2, END-5)") {
    CHECK(watch_members(Dense<i64>{1, 5}) ==
          std::vector<Seen<Members, MembersDelta>>{
              {start, true, true, Members{1}, MembersDelta{{1}, {}}},
              {start + 1us, true, true, Members{3}, MembersDelta{{3}, {1}}},
          });
}

// ---- A dictionary ----------------------------------------------------------

std::vector<Seen<Book, BookDelta>> book_seen;
std::vector<bool> book_all_valid;

/// `fn write_book(command: i64) -> dict<str, i64>`: 0 a delta that names no
/// change, 1 `A` updated to 7, 2 to 9, 3 the removal of `B`, 4
/// `invalidate(out)`, 5 `[]` whole, 6 `["A": 7]` whole, 7 `["bid": 10, "ask":
/// 12]` whole, 8 `["bid": 11]` whole, 9 the removal of `A`.
struct WriteBook {
    static constexpr auto name = "test::write_book";

    static void eval(hgraph::In<"command", hgraph::TS<i64>> command, hgraph::Out<BookSchema> out) {
        switch (command.value()) {
        case 0:
            hglrt::keyed_publish(out, BookDelta{});
            break;
        case 1:
            hglrt::keyed_publish(out, BookDelta{{{"A", 7}}, {}});
            break;
        case 2:
            hglrt::keyed_publish(out, BookDelta{{{"A", 9}}, {}});
            break;
        case 3:
            hglrt::keyed_publish(out, BookDelta{{}, {"B"}});
            break;
        case 4:
            hglrt::fn_invalidate(out);
            break;
        case 5:
            hglrt::keyed_publish(out, Book{});
            break;
        case 6:
            hglrt::keyed_publish(out, Book{{"A", 7}});
            break;
        case 7:
            hglrt::keyed_publish(out, Book{{"bid", 10}, {"ask", 12}});
            break;
        case 8:
            hglrt::keyed_publish(out, Book{{"bid", 11}});
            break;
        case 9:
            hglrt::keyed_publish(out, BookDelta{{}, {"A"}});
            break;
        default:
            break;
        }
    }
};

struct ReadBook {
    static constexpr auto name = "test::read_book";

    static void eval(hgraph::In<"book", BookSchema, hgraph::InputValidity::Unchecked> book,
                     hgraph::DateTime now) {
        book_seen.push_back(seen_of(now, book));
        book_all_valid.push_back(hglrt::fn_all_valid(book));
    }
};

std::vector<Seen<Book, BookDelta>> watch_book(const Dense<i64>& commands) {
    book_seen.clear();
    book_all_valid.clear();
    (void)hglrt::testing::run([&](hgraph::Wiring& wiring, datetime) {
        hgraph::wire<ReadBook>(wiring, hgraph::wire<WriteBook>(wiring, replayed(wiring, commands)));
    });
    return book_seen;
}

TEST_CASE("a dictionary's delta that names no change ticks only where it makes it valid (TIME-7, TIME-9)") {
    CHECK(watch_book(Dense<i64>{0, 0, 4, 0}) == std::vector<Seen<Book, BookDelta>>{
                                                    {start, true, true, Book{}, BookDelta{}},
                                                    {start + 2us, false, false, std::nullopt, std::nullopt},
                                                    {start + 3us, true, true, Book{}, BookDelta{}},
                                                });
    // TIME-9: "It is true of a valid empty collection. `all_valid` of a
    // collection that is not valid is false."
    CHECK(book_all_valid == std::vector<bool>{true, false, true});
}

TEST_CASE("a removal of a key the dictionary does not hold is no tick, and a removed key is gone (TYPE-16)") {
    CHECK(watch_book(Dense<i64>{1, 3, 2, 9, 1}) ==
          std::vector<Seen<Book, BookDelta>>{
              {start, true, true, Book{{"A", 7}}, BookDelta{{{"A", 7}}, {}}},
              {start + 2us, true, true, Book{{"A", 9}}, BookDelta{{{"A", 9}}, {}}},
              {start + 3us, true, true, Book{}, BookDelta{{}, {"A"}}},
              {start + 4us, true, true, Book{{"A", 7}}, BookDelta{{{"A", 7}}, {}}},
          });
}

TEST_CASE("ignored dictionary removals establish validity once (TIME-7, TYPE-16)") {
    CHECK(watch_book(Dense<i64>{3, 3, 1, 3, 9, 3}) ==
          std::vector<Seen<Book, BookDelta>>{
              {start, true, true, Book{}, BookDelta{}},
              {start + 2us, true, true, Book{{"A", 7}}, BookDelta{{{"A", 7}}, {}}},
              {start + 4us, true, true, Book{}, BookDelta{{}, {"A"}}},
          });
    CHECK(book_all_valid == std::vector<bool>{true, true, true});
}

TEST_CASE("ignored removals restore an invalidated dictionary (TIME-7, END-4)") {
    CHECK(watch_book(Dense<i64>{1, 4, 3, 3}) ==
          std::vector<Seen<Book, BookDelta>>{
              {start, true, true, Book{{"A", 7}}, BookDelta{{{"A", 7}}, {}}},
              {start + 1us, false, false, std::nullopt, std::nullopt},
              {start + 2us, true, true, Book{}, BookDelta{}},
          });
    CHECK(book_all_valid == std::vector<bool>{true, false, true});
    // The corresponding set operation already has this validity transition.
    CHECK(watch_members(Dense<i64>{3, 3, 4, 3}) ==
          std::vector<Seen<Members, MembersDelta>>{
              {start, true, true, Members{}, MembersDelta{}},
              {start + 2us, false, false, std::nullopt, std::nullopt},
              {start + 3us, true, true, Members{}, MembersDelta{}},
          });
}

TEST_CASE("a dictionary given whole publishes each entry, and an empty one given to an empty one is none "
          "(TIME-7)") {
    CHECK(watch_book(Dense<i64>{5, 5, 6, 6, 7, 8}) ==
          std::vector<Seen<Book, BookDelta>>{
              {start, true, true, Book{}, BookDelta{}},
              {start + 2us, true, true, Book{{"A", 7}}, BookDelta{{{"A", 7}}, {}}},
              {start + 3us, true, true, Book{{"A", 7}}, BookDelta{{{"A", 7}}, {}}},
              {start + 4us, true, true, Book{{"bid", 10}, {"ask", 12}},
               BookDelta{{{"bid", 10}, {"ask", 12}}, {"A"}}},
              {start + 5us, true, true, Book{{"bid", 11}}, BookDelta{{{"bid", 11}}, {"ask"}}},
          });
}

TEST_CASE("an invalidated dictionary is empty and not valid, and a whole one makes it valid (END-4)") {
    CHECK(watch_book(Dense<i64>{1, 4, 5}) ==
          std::vector<Seen<Book, BookDelta>>{
              {start, true, true, Book{{"A", 7}}, BookDelta{{{"A", 7}}, {}}},
              {start + 1us, false, false, std::nullopt, std::nullopt},
              {start + 2us, true, true, Book{}, BookDelta{}},
          });
}

// ---- A dictionary whose values are nullable ---------------------------------

using OptionalBook = hglrt::dict<str, std::optional<i64>>;
using OptionalBookDelta = hglrt::dict_delta<str, std::optional<i64>>;
using OptionalBookSchema = hgraph::TSD<str, hgraph::TS<hgraph::Optional<i64>>>;
using NullableDelta = hglrt::delta_t<std::optional<i64>>;

std::vector<Seen<OptionalBook, OptionalBookDelta>> optional_book_seen;

/// `fn write_optional_book(command: i64) -> dict<str, i64?>`: 1 `["A": 1]`
/// whole, 2 `["A": null]` whole, 3 `["A": 1, "B": null]` whole, 4 the
/// removal of `A`, 5 `A` updated to null (TYPE-14, TYPE-15, TYPE-16).
struct WriteOptionalBook {
    static constexpr auto name = "test::write_optional_book";

    static void eval(hgraph::In<"command", hgraph::TS<i64>> command,
                     hgraph::Out<OptionalBookSchema> out) {
        switch (command.value()) {
        case 1:
            hglrt::keyed_publish(out, OptionalBook{{"A", 1}});
            break;
        case 2:
            hglrt::keyed_publish(out, OptionalBook{{"A", std::nullopt}});
            break;
        case 3:
            hglrt::keyed_publish(out, OptionalBook{{"A", 1}, {"B", std::nullopt}});
            break;
        case 4:
            hglrt::keyed_publish(out, OptionalBookDelta{{}, {"A"}});
            break;
        case 5:
            hglrt::keyed_publish(out, OptionalBookDelta{{{"A", NullableDelta{std::nullopt}}}, {}});
            break;
        default:
            break;
        }
    }
};

struct ReadOptionalBook {
    static constexpr auto name = "test::read_optional_book";

    static void eval(hgraph::In<"book", OptionalBookSchema, hgraph::InputValidity::Unchecked> book,
                     hgraph::DateTime now) {
        optional_book_seen.push_back(seen_of(now, book));
    }
};

std::vector<Seen<OptionalBook, OptionalBookDelta>> watch_optional_book(const Dense<i64>& commands) {
    optional_book_seen.clear();
    (void)hglrt::testing::run([&](hgraph::Wiring& wiring, datetime) {
        hgraph::wire<ReadOptionalBook>(
            wiring, hgraph::wire<WriteOptionalBook>(wiring, replayed(wiring, commands)));
    });
    return optional_book_seen;
}

TEST_CASE("a dictionary of nullables given whole publishes each entry, a null among them "
          "(TYPE-14, TYPE-15, TIME-7)") {
    CHECK(watch_optional_book(Dense<i64>{1, 2, 3}) ==
          std::vector<Seen<OptionalBook, OptionalBookDelta>>{
              {start, true, true, OptionalBook{{"A", 1}}, OptionalBookDelta{{{"A", 1}}, {}}},
              {start + 1us, true, true, OptionalBook{{"A", std::nullopt}},
               OptionalBookDelta{{{"A", NullableDelta{std::nullopt}}}, {}}},
              {start + 2us, true, true, OptionalBook{{"A", 1}, {"B", std::nullopt}},
               OptionalBookDelta{{{"A", 1}, {"B", NullableDelta{std::nullopt}}}, {}}},
          });
}

TEST_CASE("a delta of a dictionary of nullables removes an entry and updates one to null (TYPE-16)") {
    CHECK(watch_optional_book(Dense<i64>{1, 4, 5}) ==
          std::vector<Seen<OptionalBook, OptionalBookDelta>>{
              {start, true, true, OptionalBook{{"A", 1}}, OptionalBookDelta{{{"A", 1}}, {}}},
              {start + 1us, true, true, OptionalBook{}, OptionalBookDelta{{}, {"A"}}},
              {start + 2us, true, true, OptionalBook{{"A", std::nullopt}},
               OptionalBookDelta{{{"A", NullableDelta{std::nullopt}}}, {}}},
          });
}

/// What a reader saw of one entry of a dictionary: `valid`, `modified`,
/// `last_modified`, its delta where it has one, its value read into a
/// `result`, and the code of the failure of its plain read.
struct EntrySeen {
    bool valid;
    bool modified;
    std::optional<datetime> last_modified;
    std::optional<i64> delta;
    std::optional<i64> value;
    std::optional<std::string> failed;

    friend bool operator==(const EntrySeen&, const EntrySeen&) = default;
};

std::vector<std::pair<EntrySeen, EntrySeen>> entries_seen;

EntrySeen entry_seen(const hgraph::In<"book", BookSchema, hgraph::InputValidity::Unchecked>& book,
                     const str& key) {
    EntrySeen seen{hglrt::keyed_entry_valid(book, key),
                   hglrt::keyed_entry_modified(book, key),
                   hglrt::keyed_entry_last_modified(book, key),
                   std::nullopt,
                   std::nullopt,
                   std::nullopt};
    if (const auto delta = hglrt::keyed_entry_delta_checked(book, key); delta.has_value()) {
        seen.delta = *delta;
        CHECK(hglrt::keyed_entry_delta(book, key) == *delta);
    } else {
        CHECK(delta.error().code == "value.unset_read");
    }
    if (const auto value = hglrt::keyed_entry_result(book, key); value.has_value()) {
        seen.value = *value;
        CHECK(hglrt::keyed_entry_value(book, key) == *value);
    } else {
        try {
            (void)hglrt::keyed_entry_value(book, key);
        } catch (const hglrt::Failure& failure) {
            seen.failed = failure.error().code;
        }
    }
    return seen;
}

/// Reads the entries `A` and `Z` of its book in each evaluation.
struct ReadEntries {
    static constexpr auto name = "test::read_entries";

    static void eval(hgraph::In<"book", BookSchema, hgraph::InputValidity::Unchecked> book) {
        entries_seen.emplace_back(entry_seen(book, "A"), entry_seen(book, "Z"));
    }
};

TEST_CASE("an entry of a dictionary is an endpoint whether or not the dictionary holds it (TIME-1, TIME-9)") {
    entries_seen.clear();
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, datetime) {
        hgraph::wire<ReadEntries>(wiring,
                                  hgraph::wire<WriteBook>(wiring, replayed(wiring, Dense<i64>{1, 5, 6})));
    });
    const EntrySeen absent{false, false, std::nullopt, std::nullopt, std::nullopt, "value.unset_read"};
    // The whole `[]` removes `A`: its entry is then one the dictionary does
    // not hold, as `Z` always is.
    CHECK(entries_seen == std::vector<std::pair<EntrySeen, EntrySeen>>{
                              {{true, true, start, 7, 7, std::nullopt}, absent},
                              {absent, absent},
                              {{true, true, start + 2us, 7, 7, std::nullopt}, absent},
                          });
}

std::vector<std::optional<std::string>> early_codes;

/// Reads its set whole in each evaluation, whether or not it is valid, and
/// keeps the code of the failure where the read fails.
struct ReadEarly {
    static constexpr auto name = "test::read_early";

    static void eval(hgraph::In<"probe", hgraph::TS<i64>, hgraph::InputValidity::Unchecked>,
                     hgraph::In<"members", MembersSchema, hgraph::InputValidity::Unchecked> members) {
        try {
            (void)hglrt::keyed_value(members);
            early_codes.emplace_back(std::nullopt);
        } catch (const hglrt::Failure& failure) {
            early_codes.push_back(failure.error().code);
        }
    }
};

TEST_CASE("a set that is not valid fails a read of it whole (TIME-1, ERR-14)") {
    early_codes.clear();
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, datetime) {
        hgraph::wire<ReadEarly>(
            wiring, replayed(wiring, Dense<i64>{0, 0}),
            hgraph::wire<WriteMembers>(wiring, replayed(wiring, Dense<i64>{std::nullopt, 1})));
    });
    CHECK(early_codes == std::vector<std::optional<std::string>>{"value.unset_read", std::nullopt});
}

// ---- A dictionary of tuples -------------------------------------------------

using TupleEntry = std::tuple<i64, i64>;
using TupleSchema =
    hgraph::UnNamedTSB<hgraph::Field<"0", hgraph::TS<i64>>, hgraph::Field<"1", hgraph::TS<i64>>>;
using TupleBookSchema = hgraph::TSD<str, TupleSchema>;
using TupleBookInput = hgraph::In<"book", TupleBookSchema>;

/// The first step gives only position 0 of the entry. The second completes it.
struct WriteTupleEntry {
    static constexpr auto name = "test::write_tuple_entry";

    static void eval(hgraph::In<"step", hgraph::TS<i64>> step, hgraph::Out<TupleBookSchema> out) {
        using Delta = hglrt::dict_delta<str, TupleEntry>;
        const hglrt::delta_t<TupleEntry> part = step.value() == 0
                                                    ? hglrt::delta_t<TupleEntry>{3, std::nullopt}
                                                    : hglrt::delta_t<TupleEntry>{std::nullopt, 8};
        hglrt::keyed_publish(out, Delta{{{"A", part}}, {}});
    }
};

void read_whole_book_at_hgl_source(const TupleBookInput& book);
void read_tuple_entry_at_hgl_source(const TupleBookInput& book);
hglrt::result<TupleEntry> read_tuple_result_at_hgl_source(const TupleBookInput& book);

std::size_t tuple_book_reads = 0;

struct ReadTupleEntry {
    static constexpr auto name = "test::read_tuple_entry";

    static void eval(hgraph::In<"step", hgraph::TS<i64>> step, TupleBookInput book) {
        ++tuple_book_reads;
        CHECK(hglrt::keyed_entry_valid(book, "A"));
        if (step.value() == 0) {
            const auto check_location = [&](auto read, unsigned line) {
                try {
                    read(book);
                    FAIL("expected an unset read");
                } catch (const hglrt::Failure& failure) {
                    CHECK(failure.error().code == "value.unset_read");
                    CHECK(std::string_view{failure.where().file_name()} == "demo/dictionary_reads.hgl");
                    CHECK(failure.where().line() == line);
                }
            };
            check_location(read_whole_book_at_hgl_source, 12);
            check_location(read_tuple_entry_at_hgl_source, 18);
            const auto result = read_tuple_result_at_hgl_source(book);
            REQUIRE_FALSE(result.has_value());
            CHECK(result.error().code == "value.unset_read");
        } else {
            const auto result = read_tuple_result_at_hgl_source(book);
            REQUIRE(result.has_value());
            CHECK(*result == TupleEntry{3, 8});
        }
    }
};

TEST_CASE("partial dictionary tuples keep the place of a failing read and give err in a result (ERR-14)") {
    tuple_book_reads = 0;
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, datetime) {
        const auto step = replayed(wiring, Dense<i64>{0, 1});
        hgraph::wire<ReadTupleEntry>(wiring, step, hgraph::wire<WriteTupleEntry>(wiring, step));
    });
    CHECK(tuple_book_reads == 2);
}

// ---- A dictionary of lists --------------------------------------------------

using Row = hglrt::list<i64>;
using RowDelta = hglrt::delta_t<Row>;
using RowsSchema = hgraph::TSD<str, hgraph::TSL<hgraph::TS<i64>>>;
using Rows = hglrt::dict<str, Row>;
using RowsDelta = hglrt::endpoint_read<RowsSchema>::delta_type;

/// Each entry publishes as a list does (TYPE-16), not as hgraph's delta of one.
struct WriteRows {
    static constexpr auto name = "test::write_rows";

    static void eval(hgraph::In<"step", hgraph::TS<i64>> step, hgraph::Out<RowsSchema> out) {
        const auto change = [&](RowDelta delta) { hglrt::keyed_publish(out, RowsDelta{{{"a", std::move(delta)}}, {}}); };
        switch (step.value()) {
        case 0:
            hglrt::keyed_publish(out, RowsDelta{{}, {"z"}});
            break;
        case 1:
            hglrt::keyed_publish(out, Rows{{"a", {1, 2, 3}}, {"b", {4}}});
            break;
        case 2:
            // Smaller by two.
            change(RowDelta{.size_modified = -2});
            break;
        case 3:
            // Past the end, which extends the list.
            change(RowDelta{.updated = {{1, 8}}});
            break;
        case 4:
            // Removed and given again: nothing shows of the old list (TIME-7).
            hglrt::keyed_publish(out, RowsDelta{{}, {"a"}});
            change(RowDelta{.updated = {{0, 9}}});
            break;
        case 5:
            hglrt::keyed_publish(out, Rows{{"a", {9}}});
            break;
        case 6:
            hglrt::keyed_publish(out, RowsDelta{{}, {"z"}});
            break;
        default:
            try {
                change(RowDelta{.updated = {{-1, 1}}});
                FAIL("expected a failed write");
            } catch (const hglrt::Failure& failure) {
                CHECK(failure.error().code == "value.index_out_of_range");
            }
        }
    }
};

struct RowsSeen {
    i64 step;
    Rows rows;
    RowsDelta delta;
};
std::vector<RowsSeen> rows_seen;

struct ReadRows {
    static constexpr auto name = "test::read_rows";

    static void eval(hgraph::In<"step", hgraph::TS<i64>, hgraph::InputActivity::Passive> step,
                     hgraph::In<"rows", RowsSchema> rows) {
        rows_seen.push_back({step.value(), hglrt::keyed_value(rows), hglrt::fn_delta_value(rows)});
    }
};

TEST_CASE("a dictionary of lists publishes each entry as a list does (TIME-7, TYPE-16)") {
    rows_seen.clear();
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, datetime) {
        const auto step = replayed(wiring, Dense<i64>{0, 1, 2, 3, 4, 5, 6});
        hgraph::wire<ReadRows>(wiring, step, hgraph::wire<WriteRows>(wiring, step));
    });
    // Step 6 removes what is not held: no tick.
    REQUIRE(rows_seen.size() == 6);
    const auto check = [&](std::size_t at, const Rows& rows, const RowsDelta& delta) {
        CAPTURE(at);
        CHECK(rows_seen[at].step == static_cast<i64>(at));
        CHECK(rows_seen[at].rows == rows);
        CHECK(rows_seen[at].delta == delta);
    };
    check(0, {}, {});
    check(1, {{"a", {1, 2, 3}}, {"b", {4}}},
          {{{"a", {.updated = {{0, 1}, {1, 2}, {2, 3}}, .size_modified = 3}},
            {"b", {.updated = {{0, 4}}, .size_modified = 1}}},
           {}});
    check(2, {{"a", {1}}, {"b", {4}}}, {{{"a", {.removed = {1, 2}, .size_modified = 1}}}, {}});
    check(3, {{"a", {1, 8}}, {"b", {4}}}, {{{"a", {.updated = {{1, 8}}, .size_modified = 2}}}, {}});
    CHECK(rows_seen[4].rows == Rows{{"a", {9}}, {"b", {4}}});
    check(5, {{"a", {9}}}, {{{"a", {.updated = {{0, 9}}}}}, {"b"}});
}

TEST_CASE("a delta outside a list entry fails the write that publishes it (TYPE-16, EXPR-3)") {
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, datetime) {
        hgraph::wire<WriteRows>(wiring, replayed(wiring, Dense<i64>{1, 7}));
    });
}

// ---- A dictionary of atomics of a nullable list, `atomic<list<i64>?>` --------

using WholeRow = std::optional<Row>;
using WholeRowsSchema = hgraph::TSD<str, hgraph::TS<WholeRow>>;
using WholeRows = hglrt::dict<str, WholeRow>;
using WholeRowsDelta = hglrt::endpoint_read<WholeRowsSchema>::delta_type;
using WholeRowDelta = hglrt::nullable_delta<Row, Row>;

/// Each entry publishes the whole row or a null (TYPE-16).
struct WriteWholeRows {
    static constexpr auto name = "test::write_whole_rows";

    static void eval(hgraph::In<"step", hgraph::TS<i64>> step, hgraph::Out<WholeRowsSchema> out) {
        switch (step.value()) {
        case 0:
            hglrt::keyed_publish(out, WholeRows{{"a", Row{1, 2}}, {"b", std::nullopt}});
            break;
        case 1:
            hglrt::keyed_publish(out, WholeRowsDelta{{{"a", WholeRowDelta::of(std::nullopt)}}, {}});
            break;
        case 2: {
            // TIME-7: writes that cancel in one evaluation publish nothing.
            hglrt::KeyedEvaluation<decltype(out)> evaluation{out};
            evaluation.run([](auto& staged) {
                hglrt::keyed_publish(staged, WholeRowsDelta{{{"c", WholeRowDelta{Row{3}}}}, {}});
                hglrt::keyed_publish(staged, WholeRowsDelta{{}, {"c"}});
            });
            break;
        }
        default:
            hglrt::keyed_publish(out, WholeRowsDelta{{{"a", WholeRowDelta{Row{1, 2}}}}, {"b"}});
        }
    }
};

struct WholeRowsSeen {
    WholeRows rows;
    WholeRowsDelta delta;
};
std::vector<WholeRowsSeen> whole_rows_seen;

struct ReadWholeRows {
    static constexpr auto name = "test::read_whole_rows";

    static void eval(hgraph::In<"rows", WholeRowsSchema> rows) {
        whole_rows_seen.push_back({hglrt::keyed_value(rows), hglrt::fn_delta_value(rows)});
    }
};

TEST_CASE("an atomic entry of a nullable list publishes the whole list or a null (TYPE-9, TYPE-16)") {
    whole_rows_seen.clear();
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, datetime) {
        hgraph::wire<ReadWholeRows>(wiring,
                                    hgraph::wire<WriteWholeRows>(wiring, replayed(wiring, Dense<i64>{0, 1, 2, 3})));
    });
    // Step 2 cancels: no tick.
    REQUIRE(whole_rows_seen.size() == 3);
    CHECK(whole_rows_seen[0].rows == WholeRows{{"a", Row{1, 2}}, {"b", std::nullopt}});
    CHECK(whole_rows_seen[0].delta ==
          WholeRowsDelta{{{"a", WholeRowDelta{Row{1, 2}}}, {"b", WholeRowDelta::of(std::nullopt)}}, {}});
    CHECK(whole_rows_seen[1].rows == WholeRows{{"a", std::nullopt}, {"b", std::nullopt}});
    CHECK(whole_rows_seen[1].delta == WholeRowsDelta{{{"a", WholeRowDelta::of(std::nullopt)}}, {}});
    CHECK(whole_rows_seen[2].rows == WholeRows{{"a", Row{1, 2}}});
    CHECK(whole_rows_seen[2].delta == WholeRowsDelta{{{"a", WholeRowDelta{Row{1, 2}}}}, {"b"}});
}

// ---- Traces ----------------------------------------------------------------

TEST_CASE("a set's and a dictionary's whole trace cells publish their change from the cells before (TST-9)") {
    using SetCell = hglrt::testing::Cell<Members>;
    using Whole = hglrt::testing::Whole<Members>;
    const auto set_items = hglrt::testing::replay_items(
        Dense<Members>{SetCell{Whole{{1, 2}}}, SetCell{Whole{{1, 2}}}, SetCell{MembersDelta{{3}, {1}}},
                       std::nullopt, SetCell{Whole{{4}}}},
        start);
    REQUIRE(set_items.size() == 4);
    CHECK(std::get<1>(set_items[0]) == MembersDelta{{1, 2}, {}});
    // A set given the members it holds names no change (TIME-7).
    CHECK(std::get<1>(set_items[1]) == MembersDelta{});
    CHECK(std::get<1>(set_items[2]) == MembersDelta{{3}, {1}});
    CHECK(std::get<1>(set_items[3]) == MembersDelta{{4}, {2, 3}});

    using BookCell = hglrt::testing::Cell<Book>;
    using WholeBook = hglrt::testing::Whole<Book>;
    const auto book_items = hglrt::testing::replay_items(
        Dense<Book>{BookCell{WholeBook{{{"bid", 10}, {"ask", 12}}}}, BookCell{WholeBook{{{"bid", 11}}}}},
        start);
    REQUIRE(book_items.size() == 2);
    CHECK(std::get<1>(book_items[0]) == BookDelta{{{"bid", 10}, {"ask", 12}}, {}});
    CHECK(std::get<1>(book_items[1]) == BookDelta{{{"bid", 11}}, {"ask"}});

    // A nullable value's cells are the entry's own: a whole one the
    // `nullable_delta` that holds what it holds, a null among them, and a
    // delta cell as it is (TYPE-14, TYPE-16).
    using OptionalBookCell = hglrt::testing::Cell<OptionalBook>;
    using WholeOptionalBook = hglrt::testing::Whole<OptionalBook>;
    const auto optional_items = hglrt::testing::replay_items(
        Dense<OptionalBook>{OptionalBookCell{WholeOptionalBook{{{"x", 1}, {"y", std::nullopt}}}},
                            OptionalBookCell{WholeOptionalBook{{{"x", std::nullopt}}}},
                            OptionalBookCell{OptionalBookDelta{{{"y", 2}}, {"x"}}}},
        start);
    REQUIRE(optional_items.size() == 3);
    CHECK(std::get<1>(optional_items[0]) ==
          OptionalBookDelta{{{"x", 1}, {"y", NullableDelta{std::nullopt}}}, {}});
    CHECK(std::get<1>(optional_items[1]) ==
          OptionalBookDelta{{{"x", NullableDelta{std::nullopt}}}, {"y"}});
    CHECK(std::get<1>(optional_items[2]) == OptionalBookDelta{{{"y", 2}}, {"x"}});
}

TEST_CASE("a set, a dictionary and their deltas have their HGL names and text") {
    CHECK(hglrt::type_name<Members>() == "set<i64>");
    CHECK(hglrt::type_name<hglrt::list<std::tuple<datetime, BookDelta>>>() ==
          "list<tuple<datetime, delta<dict<str, i64>>>>");
    CHECK(hglrt::testing::text_of(Members{2, 1}) == "[1, 2]");
    CHECK(hglrt::testing::text_of(Book{{"b", 2}, {"a", 1}}) == "[\"a\": 1, \"b\": 2]");
    CHECK(hglrt::testing::text_of(MembersDelta{{3}, {1}}) == "delta<set<i64>>(added: [3], removed: [1])");
    CHECK(hglrt::testing::text_of(BookDelta{{{"a", 1}}, {"b"}}) ==
          "delta<dict<str, i64>>(updated: [\"a\": 1], removed: [\"b\"])");
}

// ---- Staged KeyedEvaluation observers (TIME-7, TIME-9, END-3) --------------

struct StagedBookStep {
    bool before_all_valid{};
    bool mid_all_valid{};
    bool after_all_valid{};
    bool after_modified{};
    std::optional<BookDelta> mid_delta{};
    std::optional<BookDelta> after_delta{};

    friend bool operator==(const StagedBookStep&, const StagedBookStep&) = default;
};

std::vector<StagedBookStep> staged_book_steps;

struct StagedBookWriter {
    static constexpr auto name = "test::staged_book_writer";

    static void eval(hgraph::In<"step", hgraph::TS<i64>> step, hgraph::Out<BookSchema> out) {
        if (step.value() == 0) {
            // Seed a large dictionary plus one allocated but invalid child slot.
            Book initial;
            for (i64 i = 0; i < 200; ++i) {
                initial.insert_or_assign("k" + std::to_string(i), i);
            }
            hglrt::keyed_publish(out, initial);
            static_cast<void>(out[str{"bad"}]);
            return;
        }
        hglrt::KeyedEvaluation<decltype(out)> staged{out};
        staged.run([&](auto& out_) {
            StagedBookStep seen;
            seen.before_all_valid = hglrt::fn_all_valid(out_);
            if (step.value() == 1) {
                // Touching another key leaves the pre-existing invalid slot unresolved.
                hglrt::keyed_publish(out_, BookDelta{{{"tmp", 1}}, {}});
                seen.mid_all_valid = hglrt::fn_all_valid(out_);
                seen.mid_delta = hglrt::fn_delta_value(out_);
                hglrt::keyed_publish(out_, BookDelta{{}, {"tmp"}});
                seen.after_all_valid = hglrt::fn_all_valid(out_);
                seen.after_modified = hglrt::fn_modified(out_);
                if (auto d = hglrt::fn_delta_value_checked(out_); d.has_value()) {
                    seen.after_delta = *d;
                }
            } else if (step.value() == 2) {
                // Removing the invalid slot flips all_valid to true while committing only that key.
                hglrt::keyed_publish(out_, BookDelta{{}, {"bad"}});
                seen.mid_all_valid = hglrt::fn_all_valid(out_);
                seen.mid_delta = hglrt::fn_delta_value(out_);
                seen.after_all_valid = hglrt::fn_all_valid(out_);
                seen.after_modified = hglrt::fn_modified(out_);
                seen.after_delta = hglrt::fn_delta_value(out_);
            } else if (step.value() == 3) {
                // Sparse churn on an all-valid dictionary stays silent downstream.
                hglrt::keyed_publish(out_, BookDelta{{{"tmp", 9}}, {}});
                seen.mid_all_valid = hglrt::fn_all_valid(out_);
                seen.mid_delta = hglrt::fn_delta_value(out_);
                hglrt::keyed_publish(out_, BookDelta{{}, {"tmp"}});
                seen.after_all_valid = hglrt::fn_all_valid(out_);
                seen.after_modified = hglrt::fn_modified(out_);
                if (auto d = hglrt::fn_delta_value_checked(out_); d.has_value()) {
                    seen.after_delta = *d;
                }
            }
            staged_book_steps.push_back(std::move(seen));
        });
    }
};

std::vector<datetime> staged_book_wakes;

struct StagedBookWatcher {
    static constexpr auto name = "test::staged_book_watcher";

    static void eval(hgraph::In<"book", BookSchema, hgraph::InputValidity::Unchecked>, hgraph::DateTime now) {
        staged_book_wakes.push_back(now);
    }
};

TEST_CASE("KeyedEvaluation staged all_valid and delta_value track pre-existing invalid entries and stay silent on cancellation") {
    staged_book_steps.clear();
    staged_book_wakes.clear();
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, datetime) {
        hgraph::wire<StagedBookWatcher>(
            wiring, hgraph::wire<StagedBookWriter>(wiring, replayed(wiring, Dense<i64>{0, 1, 2, 3})));
    });
    REQUIRE(staged_book_steps.size() == 3);
    CHECK(staged_book_steps[0] == StagedBookStep{
        false, false, false, false, BookDelta{{{"tmp", 1}}, {}}, std::nullopt});
    CHECK(staged_book_steps[1] == StagedBookStep{
        false, true, true, true, BookDelta{{}, {"bad"}}, BookDelta{{}, {"bad"}}});
    CHECK(staged_book_steps[2] == StagedBookStep{
        true, true, true, false, BookDelta{{{"tmp", 9}}, {}}, std::nullopt});
    // Steps 0 (seed) and 2 (remove "bad") wake downstream; cancelling steps 1 and 3 stay silent.
    CHECK(staged_book_wakes == std::vector<datetime>{start, start + 2us});
}

using NestedSetBook = hglrt::dict<i64, hglrt::dict<i64, Members>>;
using NestedSetBookDelta = hglrt::dict_delta<i64, hglrt::dict<i64, Members>>;
using NestedSetBookSchema = hgraph::TSD<i64, hgraph::TSD<i64, MembersSchema>>;

std::vector<Seen<NestedSetBook, NestedSetBookDelta>> nested_restore_seen;

struct NestedRestoreWriter {
    static constexpr auto name = "test::nested_restore_writer";

    static void eval(hgraph::In<"step", hgraph::TS<i64>> step, hgraph::Out<NestedSetBookSchema> out) {
        if (step.value() == 0) {
            hglrt::keyed_publish(out, NestedSetBook{{5, {{10, {1, 2}}, {20, {3}}}}});
            return;
        }
        hglrt::KeyedEvaluation<decltype(out)> staged{out};
        staged.run([&](auto& out_) {
            // Remove outer key 5, then restore only inner key 10 with {9}.
            hglrt::keyed_publish(out_, NestedSetBookDelta{{}, {5}});
            hglrt::keyed_publish(
                out_, NestedSetBookDelta{{{5, hglrt::dict_delta<i64, Members>{{{10, MembersDelta{{9}, {}}}}, {}}}},
                                         {}});
            const auto expected = NestedSetBookDelta{
                {{5, hglrt::dict_delta<i64, Members>{{{10, MembersDelta{{9}, {1, 2}}}}, {20}}}}, {}};
            CHECK(hglrt::fn_delta_value(out_) == expected);
        });
    }
};

struct NestedRestoreWatcher {
    static constexpr auto name = "test::nested_restore_watcher";

    static void eval(hgraph::In<"book", NestedSetBookSchema, hgraph::InputValidity::Unchecked> book,
                     hgraph::DateTime now) {
        nested_restore_seen.push_back(seen_of(now, book));
    }
};

TEST_CASE("KeyedEvaluation resets nested keyed descendants when restoring a removed key (TIME-7)") {
    nested_restore_seen.clear();
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, datetime) {
        hgraph::wire<NestedRestoreWatcher>(
            wiring, hgraph::wire<NestedRestoreWriter>(wiring, replayed(wiring, Dense<i64>{0, 1})));
    });
    const auto expected_delta = NestedSetBookDelta{
        {{5, hglrt::dict_delta<i64, Members>{{{10, MembersDelta{{9}, {1, 2}}}}, {20}}}}, {}};
    CHECK(nested_restore_seen ==
          std::vector<Seen<NestedSetBook, NestedSetBookDelta>>{
              {start, true, true, NestedSetBook{{5, {{10, {1, 2}}, {20, {3}}}}},
               NestedSetBookDelta{
                   {{5, hglrt::dict_delta<i64, Members>{{{10, MembersDelta{{1, 2}, {}}}, {20, MembersDelta{{3}, {}}}},
                                                        {}}}},
                   {}}},
              {start + 1us, true, true, NestedSetBook{{5, {{10, {9}}}}}, expected_delta},
          });
}

struct DirectNestedWholeWriter {
    static constexpr auto name = "test::direct_nested_whole_writer";

    static void eval(hgraph::In<"step", hgraph::TS<i64>> step, hgraph::Out<NestedSetBookSchema> out) {
        if (step.value() == 0) {
            hglrt::keyed_publish(out, NestedSetBook{{1, {{10, {100}}}}});
        } else if (step.value() == 1) {
            hglrt::keyed_publish(out, NestedSetBook{{1, {{10, {100}}}}});
        } else if (step.value() == 2) {
            hglrt::keyed_publish(out, NestedSetBook{{1, {{10, {100}}}}, {2, {{20, {200}}}}});
        } else if (step.value() == 3) {
            // Removal-only delta on an unset nested dictionary establishes a valid empty inner dictionary.
            hglrt::keyed_publish(
                out, NestedSetBookDelta{{{3, hglrt::dict_delta<i64, Members>{{}, {99}}}}, {}});
        }
    }
};

TEST_CASE("Direct nested whole writes stay silent on unchanged entries and unset inner removals validate empty "
          "(TIME-7, TYPE-16)") {
    nested_restore_seen.clear();
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, datetime) {
        hgraph::wire<NestedRestoreWatcher>(
            wiring, hgraph::wire<DirectNestedWholeWriter>(wiring, replayed(wiring, Dense<i64>{0, 1, 2, 3})));
    });
    CHECK(nested_restore_seen ==
          std::vector<Seen<NestedSetBook, NestedSetBookDelta>>{
              {start, true, true, NestedSetBook{{1, {{10, {100}}}}},
               NestedSetBookDelta{{{1, hglrt::dict_delta<i64, Members>{{{10, MembersDelta{{100}, {}}}}, {}}}}, {}}},
              {start + 2us, true, true, NestedSetBook{{1, {{10, {100}}}}, {2, {{20, {200}}}}},
               NestedSetBookDelta{{{2, hglrt::dict_delta<i64, Members>{{{20, MembersDelta{{200}, {}}}}, {}}}}, {}}},
              {start + 3us, true, true, NestedSetBook{{1, {{10, {100}}}}, {2, {{20, {200}}}}, {3, {}}},
               NestedSetBookDelta{{{3, hglrt::dict_delta<i64, Members>{}}}, {}}},
          });
}

struct StagedInvalidationWriter {
    static constexpr auto name = "test::staged_invalidation_writer";

    static void eval(hgraph::In<"step", hgraph::TS<i64>> step, hgraph::Out<NestedSetBookSchema> out) {
        hglrt::KeyedEvaluation<decltype(out)> staged{out};
        staged.run([&](auto& out_) {
            if (step.value() == 0) {
                hglrt::keyed_publish(out_, NestedSetBook{{1, {{10, {100}}}}, {2, {{20, {200}}}}});
            } else if (step.value() == 1) {
                // Publish then invalidate leaves the output invalid (END-4).
                hglrt::keyed_publish(
                    out_, NestedSetBookDelta{{{1, hglrt::dict_delta<i64, Members>{{{10, MembersDelta{{101}, {}}}}, {}}}},
                                             {}});
                hglrt::fn_invalidate(out_);
                CHECK_FALSE(hglrt::fn_valid(out_));
                CHECK_FALSE(hglrt::fn_modified(out_));
                CHECK_FALSE(hglrt::fn_all_valid(out_));
                CHECK_FALSE(hglrt::fn_last_modified(out_).has_value());
                CHECK_FALSE(hglrt::fn_delta_value_checked(out_).has_value());
            } else if (step.value() == 2) {
                hglrt::keyed_publish(out_, NestedSetBook{{1, {{10, {100}}}}, {2, {{20, {200}}}}});
            } else if (step.value() == 3) {
                // Invalidate then coalesce writes leaves the output valid and modified with the net delta.
                hglrt::fn_invalidate(out_);
                hglrt::keyed_publish(
                    out_, NestedSetBookDelta{{{1, hglrt::dict_delta<i64, Members>{{{10, MembersDelta{{101}, {}}}}, {}}}},
                                             {}});
                hglrt::keyed_publish(out_, NestedSetBookDelta{{}, {1}});
                hglrt::keyed_publish(
                    out_, NestedSetBookDelta{{{1, hglrt::dict_delta<i64, Members>{{{10, MembersDelta{{102}, {}}}}, {}}}},
                                             {}});
                CHECK(hglrt::fn_valid(out_));
                CHECK(hglrt::fn_modified(out_));
                CHECK(hglrt::fn_all_valid(out_));
                const auto expected = NestedSetBookDelta{
                    {{1, hglrt::dict_delta<i64, Members>{{{10, MembersDelta{{102}, {100}}}}, {}}}}, {2}};
                CHECK(hglrt::fn_delta_value(out_) == expected);
            }
        });
    }
};

TEST_CASE("KeyedEvaluation handles invalidate(out) ordering and coalesces post-invalidation writes (TIME-7, END-4)") {
    nested_restore_seen.clear();
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, datetime) {
        hgraph::wire<NestedRestoreWatcher>(
            wiring, hgraph::wire<StagedInvalidationWriter>(wiring, replayed(wiring, Dense<i64>{0, 1, 2, 3})));
    });
    const auto seeded = NestedSetBook{{1, {{10, {100}}}}, {2, {{20, {200}}}}};
    const auto seeded_delta = NestedSetBookDelta{
        {{1, hglrt::dict_delta<i64, Members>{{{10, MembersDelta{{100}, {}}}}, {}}},
         {2, hglrt::dict_delta<i64, Members>{{{20, MembersDelta{{200}, {}}}}, {}}}},
        {}};
    const auto restored_delta = NestedSetBookDelta{
        {{1, hglrt::dict_delta<i64, Members>{{{10, MembersDelta{{102}, {100}}}}, {}}}}, {2}};
    CHECK(nested_restore_seen ==
          std::vector<Seen<NestedSetBook, NestedSetBookDelta>>{
              {start, true, true, seeded, seeded_delta},
              {start + 1us, false, false, std::nullopt, std::nullopt},
              {start + 2us, true, true, seeded, seeded_delta},
              {start + 3us, true, true, NestedSetBook{{1, {{10, {102}}}}}, restored_delta},
          });
}

using SetBook = hglrt::dict<i64, Members>;
using SetBookDelta = hglrt::dict_delta<i64, Members>;
using SetBookSchema = hgraph::TSD<i64, MembersSchema>;

std::vector<Seen<SetBook, SetBookDelta>> set_book_invalidation_seen;

struct StagedInvalidationSiblingsWriter {
    static constexpr auto name = "test::staged_invalidation_siblings_writer";

    static void eval(hgraph::In<"step", hgraph::TS<i64>> step, hgraph::Out<SetBookSchema> out) {
        hglrt::KeyedEvaluation<decltype(out)> staged{out};
        staged.run([&](auto& out_) {
            if (step.value() == 0) {
                hglrt::keyed_publish(out_, SetBook{{1, {10}}, {2, {20}}, {3, {}}});
            } else if (step.value() == 1) {
                hglrt::fn_invalidate(out_);
                hglrt::keyed_publish(out_, SetBookDelta{{{1, MembersDelta{{10}, {}}},
                                                         {2, MembersDelta{{21}, {}}},
                                                         {3, MembersDelta{}}},
                                                        {}});
                hglrt::keyed_publish(out_, SetBookDelta{{}, {99}});
                const auto expected = SetBookDelta{{{2, MembersDelta{{21}, {20}}}}, {}};
                CHECK(hglrt::fn_valid(out_));
                CHECK(hglrt::fn_modified(out_));
                CHECK(hglrt::fn_all_valid(out_));
                CHECK(hglrt::fn_delta_value(out_) == expected);
            } else if (step.value() == 2) {
                hglrt::fn_invalidate(out_);
                hglrt::keyed_publish(out_, SetBookDelta{{{1, MembersDelta{{10}, {}}},
                                                         {2, MembersDelta{{21}, {}}},
                                                         {3, MembersDelta{}}},
                                                        {}});
                hglrt::keyed_publish(out_, SetBookDelta{{}, {99}});
                CHECK(hglrt::fn_valid(out_));
                CHECK(hglrt::fn_modified(out_));
                CHECK(hglrt::fn_all_valid(out_));
                CHECK(hglrt::fn_delta_value(out_) == SetBookDelta{});
            }
        });
    }
};

struct StagedInvalidationSiblingsWatcher {
    static constexpr auto name = "test::staged_invalidation_siblings_watcher";

    static void eval(hgraph::In<"book", SetBookSchema, hgraph::InputValidity::Unchecked> book,
                     hgraph::DateTime now) {
        set_book_invalidation_seen.push_back(seen_of(now, book));
    }
};

TEST_CASE("KeyedEvaluation commit matches staged_delta() after invalidate(out) with unchanged siblings "
          "(TIME-7, END-3, END-4)") {
    set_book_invalidation_seen.clear();
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, datetime) {
        hgraph::wire<StagedInvalidationSiblingsWatcher>(
            wiring, hgraph::wire<StagedInvalidationSiblingsWriter>(wiring, replayed(wiring, Dense<i64>{0, 1, 2})));
    });
    const auto seeded = SetBook{{1, {10}}, {2, {20}}, {3, {}}};
    const auto seeded_delta = SetBookDelta{{{1, MembersDelta{{10}, {}}},
                                            {2, MembersDelta{{20}, {}}},
                                            {3, MembersDelta{}}},
                                           {}};
    const auto updated = SetBook{{1, {10}}, {2, {21}}, {3, {}}};
    const auto updated_delta = SetBookDelta{{{2, MembersDelta{{21}, {20}}}}, {}};
    CHECK(set_book_invalidation_seen ==
          std::vector<Seen<SetBook, SetBookDelta>>{
              {start, true, true, seeded, seeded_delta},
              {start + 1us, true, true, updated, updated_delta},
              {start + 2us, true, true, updated, SetBookDelta{}},
          });
}

// ---- Direct replay vs KeyedEvaluation on hgraph 0.9.41 (TIME-7, END-3) -----

using IntBook = hglrt::dict<i64, i64>;
using IntBookDelta = hglrt::dict_delta<i64, i64>;
using IntBookSchema = hgraph::TSD<i64, hgraph::TS<i64>>;

enum class ScalarReplayCase {
    NewKeyRestore,
    HeldKeyDoubleRestore,
    HeldKeySingleAndEqualRestore,
    DisjointAndSiblingCancel,
    UpdateThenRemoveHeld,
    InvalidateThenRestore,
    CancelValid,
    CancelUnsetThenValid,
    WholeEmptyAfterDelta,
};

template <class Out>
void emit_scalar_replay_case(ScalarReplayCase scenario, i64 step, Out& out) {
    switch (scenario) {
    case ScalarReplayCase::NewKeyRestore:
        if (step == 1) {
            hglrt::keyed_publish(out, IntBook{{1, 10}});
        } else if (step == 2) {
            hglrt::keyed_publish(out, IntBookDelta{{{7, 1}}, {}});
            hglrt::keyed_publish(out, IntBookDelta{{}, {7}});
            hglrt::keyed_publish(out, IntBookDelta{{{7, 2}}, {}});
        }
        break;
    case ScalarReplayCase::HeldKeyDoubleRestore:
        if (step == 1) {
            hglrt::keyed_publish(out, IntBook{{1, 10}});
        } else if (step == 2) {
            hglrt::keyed_publish(out, IntBookDelta{{}, {1}});
            hglrt::keyed_publish(out, IntBookDelta{{{1, 11}}, {}});
            hglrt::keyed_publish(out, IntBookDelta{{}, {1}});
            hglrt::keyed_publish(out, IntBookDelta{{{1, 12}}, {}});
        }
        break;
    case ScalarReplayCase::HeldKeySingleAndEqualRestore:
        if (step == 1) {
            hglrt::keyed_publish(out, IntBook{{1, 10}, {2, 20}});
        } else if (step == 2) {
            hglrt::keyed_publish(out, IntBookDelta{{}, {2}});
            hglrt::keyed_publish(out, IntBookDelta{{{2, 21}}, {}});
        } else if (step == 3) {
            hglrt::keyed_publish(out, IntBookDelta{{}, {2}});
            hglrt::keyed_publish(out, IntBookDelta{{{2, 21}}, {}});
        }
        break;
    case ScalarReplayCase::DisjointAndSiblingCancel:
        if (step == 1) {
            hglrt::keyed_publish(out, IntBook{{1, 10}, {2, 20}});
        } else if (step == 2) {
            hglrt::keyed_publish(out, IntBookDelta{{{8, 3}}, {}});
            hglrt::keyed_publish(out, IntBookDelta{{{9, 4}}, {}});
        } else if (step == 3) {
            hglrt::keyed_publish(out, IntBookDelta{{{1, 10}, {7, 1}}, {}});
            hglrt::keyed_publish(out, IntBookDelta{{}, {7}});
        }
        break;
    case ScalarReplayCase::UpdateThenRemoveHeld:
        if (step == 1) {
            hglrt::keyed_publish(out, IntBook{{1, 10}});
        } else if (step == 2) {
            hglrt::keyed_publish(out, IntBookDelta{{{1, 11}}, {}});
            hglrt::keyed_publish(out, IntBookDelta{{}, {1}});
        }
        break;
    case ScalarReplayCase::InvalidateThenRestore:
        if (step == 1) {
            hglrt::keyed_publish(out, IntBook{{1, 10}});
        } else if (step == 2) {
            hglrt::fn_invalidate(out);
            hglrt::keyed_publish(out, IntBookDelta{{{3, 30}}, {}});
            hglrt::keyed_publish(out, IntBookDelta{{}, {3}});
            hglrt::keyed_publish(out, IntBookDelta{{{3, 31}}, {}});
        }
        break;
    case ScalarReplayCase::CancelValid:
        if (step == 1) {
            hglrt::keyed_publish(out, IntBook{{5, 1}});
        } else if (step == 2) {
            hglrt::keyed_publish(out, IntBookDelta{{{8, 1}}, {}});
            hglrt::keyed_publish(out, IntBookDelta{{}, {8}});
        }
        break;
    case ScalarReplayCase::CancelUnsetThenValid:
        if (step == 1 || step == 2) {
            hglrt::keyed_publish(out, IntBookDelta{{{8, 1}}, {}});
            hglrt::keyed_publish(out, IntBookDelta{{}, {8}});
        }
        break;
    case ScalarReplayCase::WholeEmptyAfterDelta:
        if (step == 1) {
            hglrt::keyed_publish(out, IntBook{});
        } else if (step == 2) {
            hglrt::keyed_publish(out, IntBookDelta{{{8, 2}}, {}});
            hglrt::keyed_publish(out, IntBook{});
        }
        break;
    }
}

ScalarReplayCase active_scalar_replay_case = ScalarReplayCase::NewKeyRestore;
std::vector<Seen<IntBook, IntBookDelta>> scalar_direct_seen;
std::vector<Seen<IntBook, IntBookDelta>> scalar_relay_seen;

struct DirectScalarReplayWriter {
    static constexpr auto name = "test::direct_scalar_replay_writer";

    static void eval(hgraph::In<"step", hgraph::TS<i64>> step, hgraph::Out<IntBookSchema> out) {
        emit_scalar_replay_case(active_scalar_replay_case, step.value(), out);
    }
};

struct StagedScalarReplayWriter {
    static constexpr auto name = "test::staged_scalar_replay_writer";

    static void eval(hgraph::In<"step", hgraph::TS<i64>> step, hgraph::Out<IntBookSchema> out) {
        hglrt::KeyedEvaluation<decltype(out)> staged{out};
        staged.run([&](auto& out_) { emit_scalar_replay_case(active_scalar_replay_case, step.value(), out_); });
    }
};

struct ScalarReplayDirectWatcher {
    static constexpr auto name = "test::scalar_replay_direct_watcher";

    static void eval(hgraph::In<"book", IntBookSchema, hgraph::InputValidity::Unchecked> book,
                     hgraph::DateTime now) {
        scalar_direct_seen.push_back(seen_of(now, book));
    }
};

struct ScalarReplayDeltaRelay {
    static constexpr auto name = "test::scalar_replay_delta_relay";

    static void eval(hgraph::In<"book", IntBookSchema> book, hgraph::Out<IntBookSchema> out) {
        hglrt::keyed_publish(out, hglrt::fn_delta_value(book));
    }
};

struct ScalarReplayRelayWatcher {
    static constexpr auto name = "test::scalar_replay_relay_watcher";

    static void eval(hgraph::In<"book", IntBookSchema, hgraph::InputValidity::Unchecked> book,
                     hgraph::DateTime now) {
        scalar_relay_seen.push_back(seen_of(now, book));
    }
};

struct ScalarReplayObservations {
    std::vector<Seen<IntBook, IntBookDelta>> direct;
    std::vector<Seen<IntBook, IntBookDelta>> relay;

    friend bool operator==(const ScalarReplayObservations&, const ScalarReplayObservations&) = default;
};

template <class Writer>
ScalarReplayObservations run_scalar_replay(ScalarReplayCase scenario, const Dense<i64>& steps) {
    active_scalar_replay_case = scenario;
    scalar_direct_seen.clear();
    scalar_relay_seen.clear();
    (void)hglrt::testing::run([&](hgraph::Wiring& wiring, datetime) {
        const auto produced = hgraph::wire<Writer>(wiring, replayed(wiring, steps));
        hgraph::wire<ScalarReplayDirectWatcher>(wiring, produced);
        hgraph::wire<ScalarReplayRelayWatcher>(wiring, hgraph::wire<ScalarReplayDeltaRelay>(wiring, produced));
    });
    return {scalar_direct_seen, scalar_relay_seen};
}

TEST_CASE("Direct scalar dictionary replay matches KeyedEvaluation on restored keys and disjoint updates "
          "(TIME-7, END-3, END-4)") {
    // hgraph 0.9.33 (hgraph#1953) keeps keys erased and restored in one cycle
    // in modified_items(), so direct replay and KeyedEvaluation agree on both
    // the direct output and a downstream delta_value relay.
    const auto expect_identical = [](ScalarReplayCase scenario, const Dense<i64>& steps,
                                     const std::vector<Seen<IntBook, IntBookDelta>>& expected) {
        const auto direct = run_scalar_replay<DirectScalarReplayWriter>(scenario, steps);
        const auto staged = run_scalar_replay<StagedScalarReplayWriter>(scenario, steps);
        CHECK(direct.direct == expected);
        CHECK(direct.relay == expected);
        CHECK(staged == direct);
    };

    expect_identical(ScalarReplayCase::NewKeyRestore, Dense<i64>{1, 2},
                     {
                         {start, true, true, IntBook{{1, 10}}, IntBookDelta{{{1, 10}}, {}}},
                         {start + 1us, true, true, IntBook{{1, 10}, {7, 2}}, IntBookDelta{{{7, 2}}, {}}},
                     });
    expect_identical(ScalarReplayCase::HeldKeyDoubleRestore, Dense<i64>{1, 2},
                     {
                         {start, true, true, IntBook{{1, 10}}, IntBookDelta{{{1, 10}}, {}}},
                         {start + 1us, true, true, IntBook{{1, 12}}, IntBookDelta{{{1, 12}}, {}}},
                     });
    expect_identical(ScalarReplayCase::HeldKeySingleAndEqualRestore, Dense<i64>{1, 2, 3},
                     {
                         {start, true, true, IntBook{{1, 10}, {2, 20}},
                          IntBookDelta{{{1, 10}, {2, 20}}, {}}},
                         {start + 1us, true, true, IntBook{{1, 10}, {2, 21}}, IntBookDelta{{{2, 21}}, {}}},
                         {start + 2us, true, true, IntBook{{1, 10}, {2, 21}}, IntBookDelta{{{2, 21}}, {}}},
                     });
    expect_identical(ScalarReplayCase::DisjointAndSiblingCancel, Dense<i64>{1, 2, 3},
                     {
                         {start, true, true, IntBook{{1, 10}, {2, 20}},
                          IntBookDelta{{{1, 10}, {2, 20}}, {}}},
                         {start + 1us, true, true, IntBook{{1, 10}, {2, 20}, {8, 3}, {9, 4}},
                          IntBookDelta{{{8, 3}, {9, 4}}, {}}},
                         {start + 2us, true, true, IntBook{{1, 10}, {2, 20}, {8, 3}, {9, 4}},
                          IntBookDelta{{{1, 10}}, {}}},
                     });
    expect_identical(ScalarReplayCase::UpdateThenRemoveHeld, Dense<i64>{1, 2},
                     {
                         {start, true, true, IntBook{{1, 10}}, IntBookDelta{{{1, 10}}, {}}},
                         {start + 1us, true, true, IntBook{}, IntBookDelta{{}, {1}}},
                     });
    expect_identical(ScalarReplayCase::InvalidateThenRestore, Dense<i64>{1, 2},
                     {
                         {start, true, true, IntBook{{1, 10}}, IntBookDelta{{{1, 10}}, {}}},
                         {start + 1us, true, true, IntBook{{3, 31}}, IntBookDelta{{{3, 31}}, {1}}},
                     });
}

TEST_CASE("direct replay and KeyedEvaluation both stay silent on scalar dictionary cancellation (TIME-7)") {
    // hgraph 0.9.33 to 0.9.35 marked the dictionary modified and woke direct
    // subscribers with an empty delta when same-cycle writes cancelled.
    // hgraph 0.9.36 leaves it quiet (hgraph#2005), so direct replay is checked against the
    // SDK here. KeyedEvaluation still stages the writes for the reads within
    // an evaluation (END-3, END-4).
    {
        const auto direct = run_scalar_replay<DirectScalarReplayWriter>(ScalarReplayCase::CancelValid,
                                                                        Dense<i64>{1, 2});
        const auto staged = run_scalar_replay<StagedScalarReplayWriter>(ScalarReplayCase::CancelValid,
                                                                        Dense<i64>{1, 2});
        const std::vector<Seen<IntBook, IntBookDelta>> silent{
            {start, true, true, IntBook{{5, 1}}, IntBookDelta{{{5, 1}}, {}}},
        };
        CHECK(staged.direct == silent);
        CHECK(staged.relay == silent);
        CHECK(direct.direct == silent);
        CHECK(direct.relay == silent);
    }
    {
        const auto direct = run_scalar_replay<DirectScalarReplayWriter>(
            ScalarReplayCase::CancelUnsetThenValid, Dense<i64>{1, 2});
        const auto staged = run_scalar_replay<StagedScalarReplayWriter>(
            ScalarReplayCase::CancelUnsetThenValid, Dense<i64>{1, 2});
        const std::vector<Seen<IntBook, IntBookDelta>> valid_empty_once{
            {start, true, true, IntBook{}, IntBookDelta{}},
        };
        CHECK(staged.direct == valid_empty_once);
        CHECK(staged.relay == valid_empty_once);
        CHECK(direct.direct == valid_empty_once);
        CHECK(direct.relay == valid_empty_once);
    }
    {
        const auto direct = run_scalar_replay<DirectScalarReplayWriter>(
            ScalarReplayCase::WholeEmptyAfterDelta, Dense<i64>{1, 2});
        const auto staged = run_scalar_replay<StagedScalarReplayWriter>(
            ScalarReplayCase::WholeEmptyAfterDelta, Dense<i64>{1, 2});
        const std::vector<Seen<IntBook, IntBookDelta>> valid_empty_once{
            {start, true, true, IntBook{}, IntBookDelta{}},
        };
        CHECK(staged.direct == valid_empty_once);
        CHECK(staged.relay == valid_empty_once);
        CHECK(direct.direct == valid_empty_once);
        CHECK(direct.relay == valid_empty_once);
    }
}

// ---- Nested and atomic dictionaries on hgraph 0.9.41 (#1812) --------------

/// As in generated code, the atomic endpoint carries the native bundle whole.
/// Its entry delta is Fill, not the field-by-field delta of a struct (TYPE-16).
struct Fill {
    i64 instrument;
    i64 quantity;

    friend bool operator==(const Fill&, const Fill&) = default;
};

} // namespace

template <>
struct hglrt::delta_of<Fill> {
    struct type {
        std::optional<i64> instrument;
        std::optional<i64> quantity;
    };
};

template <>
struct hgraph::native_bundle<Fill> {
    using schema = NominalBundle<"test.keyed", "Fill", false, BundleParents<>, BundleArguments<>,
                                 Field<"instrument", Int>, Field<"quantity", Int>>;
    static constexpr auto members = std::tuple{&Fill::instrument, &Fill::quantity};
};

namespace {

/// Replay the same writes through both producer paths. A passive sample driven
/// by the command sees the held value and checked delta even on silent cycles.
/// Count actual subscriber wakes separately from core record's valid, modified
/// entries, using the endpoint delta for atomic dictionaries (#1429).
template <class Schema>
struct DictionaryReplay {
    using Value = typename hglrt::keyed_form<Schema>::type;
    using Delta = typename hglrt::endpoint_read<Schema>::delta_type;
    struct Invalidate {};
    struct Step {
        std::vector<std::variant<Delta, Value, Invalidate>> writes;
        std::optional<Value> held;
        std::optional<Delta> delta;
    };

    static inline std::vector<Step> script;
    static inline std::vector<Seen<Value, Delta>> samples;
    static inline std::vector<datetime> wakes;
    static inline std::vector<datetime> key_wakes;
    static inline std::vector<std::pair<datetime, Delta>> trace;

    template <class Out>
    static void publish(Out& out, const Step& step) {
        const auto before = hglrt::fn_last_modified(out);
        for (const auto& write : step.writes) {
            if (const auto* delta = std::get_if<Delta>(&write)) {
                hglrt::keyed_publish(out, *delta);
            } else if (const auto* whole = std::get_if<Value>(&write)) {
                hglrt::keyed_publish(out, *whole);
            } else {
                hglrt::fn_invalidate(out);
                CHECK_FALSE(hglrt::fn_valid(out));
                CHECK_FALSE(hglrt::fn_modified(out));
                CHECK_FALSE(hglrt::fn_delta_value_checked(out).has_value());
                CHECK_FALSE(hglrt::fn_last_modified(out).has_value());
            }
        }
        CHECK(hglrt::fn_valid(out) == step.held.has_value());
        CHECK(hglrt::fn_all_valid(out) == step.held.has_value());
        CHECK(hglrt::fn_modified(out) == step.delta.has_value());
        const auto change = hglrt::fn_delta_value_checked(out);
        CHECK(change.has_value() == step.delta.has_value());
        if (change) {
            CHECK(*change == step.delta);
        } else if (step.held) {
            // END-6: cancellation retains the previous publication time.
            CHECK(hglrt::fn_last_modified(out) == before);
        }
    }

    template <bool Staged>
    struct Writer {
        static constexpr auto name = "test::dictionary_writer";

        static void eval(hgraph::In<"index", hgraph::TS<i64>> index, hgraph::Out<Schema> out) {
            const auto i = index.value();
            CAPTURE(i);
            if constexpr (Staged) {
                hglrt::KeyedEvaluation<decltype(out)> staged{out};
                staged.run([&](auto& pending) { publish(pending, script.at(i)); });
            } else {
                publish(out, script.at(i));
            }
        }
    };

    struct Sample {
        static constexpr auto name = "test::dictionary_sample";

        static void eval(hgraph::In<"index", hgraph::TS<i64>>,
                         hgraph::In<"book", Schema, hgraph::InputActivity::Passive,
                                    hgraph::InputValidity::Unchecked> book, hgraph::DateTime now) {
            samples.push_back(seen_of(now, book));
        }
    };

    struct Record {
        static constexpr auto name = "test::dictionary_record";

        static void eval(hgraph::In<"book", Schema, hgraph::InputValidity::Unchecked> book,
                         hgraph::DateTime now) {
            wakes.push_back(now);
            if (hglrt::fn_valid(book) && hglrt::fn_modified(book)) {
                trace.emplace_back(now, hglrt::fn_delta_value(book));
            }
        }
    };

    struct WatchKeys {
        static constexpr auto name = "test::dictionary_keys";

        static void eval(hgraph::In<"keys", MembersSchema, hgraph::InputValidity::Unchecked>,
                         hgraph::DateTime now) {
            key_wakes.push_back(now);
        }
    };

    struct Wakes {
        std::vector<datetime> dictionary;
        std::vector<datetime> keys;
    };

    template <bool Staged>
    static void check(const std::vector<Step>& steps) {
        CAPTURE(Staged);
        script = steps;
        samples.clear();
        wakes.clear();
        key_wakes.clear();
        trace.clear();
        Dense<i64> indices;
        Wakes expected;
        std::optional<Members> prior_keys;
        std::vector<std::pair<datetime, Delta>> expected_trace;
        for (const auto& step : steps) {
            const auto now = start + 1us * static_cast<i64>(indices.size());
            indices.emplace_back(static_cast<i64>(indices.size()));
            // END-4, END-5: only a previously valid output can become invalid.
            if (step.delta || (prior_keys && !step.held)) {
                expected.dictionary.push_back(now);
            }
            // SET-1: keys observes published membership, including validity.
            const auto keys = step.held.transform([](const auto& value) {
                return hglrt::keys_dict_K__V_(value);
            });
            if (keys != prior_keys) {
                expected.keys.push_back(now);
            }
            prior_keys = keys;
            if (step.delta) {
                expected_trace.emplace_back(now, *step.delta);
            }
        }
        (void)hglrt::testing::run([&](hgraph::Wiring& wiring, datetime) {
            const auto index = replayed(wiring, indices);
            const auto output = hgraph::wire<Writer<Staged>>(wiring, index);
            hgraph::wire<Sample>(wiring, index, output);
            hgraph::wire<Record>(wiring, output);
            hgraph::wire<WatchKeys>(wiring, hglrt::wire_keys_dict_K__V_(wiring, output));
        });
        REQUIRE(samples.size() == steps.size());
        for (std::size_t i = 0; i < steps.size(); ++i) {
            CAPTURE(i);
            CHECK(samples[i].value == steps[i].held);
            CHECK(samples[i].modified == steps[i].delta.has_value());
            CHECK(samples[i].delta == steps[i].delta);
        }
        CHECK(wakes == expected.dictionary);
        CHECK(key_wakes == expected.keys);
        CHECK(trace == expected_trace);
    }

    static void both(const std::vector<Step>& steps) {
        check<true>(steps);
        check<false>(steps);
    }
};

TEST_CASE("atomic dictionary replay on the SDK (TIME-7, TYPE-16, END-3, END-4, TST-5)") {
    using Replay = DictionaryReplay<hgraph::TSD<i64, hgraph::TS<Fill>>>;
    using D = Replay::Delta;
    using V = Replay::Value;
    static_assert(std::is_same_v<D, hglrt::dict_delta<i64, Fill, Fill>>);
    static_assert(!std::is_same_v<D, hglrt::delta_t<V>>);
    const D add{{{8, {8, 80}}}, {}};
    const D remove{{}, {8}};
    const V seed{{1, {1, 10}}, {2, {2, 20}}};
    const V changed{{1, {1, 11}}, {2, {2, 20}}};
    const D update{{{1, {1, 11}}}, {}};
    // TIME-7, END-3, END-5, SET-1: a whole assignment followed by
    // removal cancels on a valid empty dictionary. Clearing a held book
    // before restoring its key changes only the entry.
    const V one{{1, {1, 10}}};
    const V restored{{1, {1, 11}}};
    const Replay::Step empty{{V{}}, V{}, D{}};
    const Replay::Step cancel{{one, D{{}, {1}}}, V{}, std::nullopt};
    const Replay::Step publish{{one}, one, D{one, {}}};
    const Replay::Step restore{{V{}, update}, restored, update};
    // Direct replay agrees since hgraph 0.9.39 (hgraph#2199).
    Replay::both({empty, cancel, publish, restore});

    // Reverse order: remove by delta, then restore by whole assignment.
    Replay::both({publish, {{D{{}, {1}}, restored}, restored, update}});

    // END-4, END-5, SET-1: publish then invalidate while unset is silent.
    // Restoring the same keys publishes the changed entries alone. Direct
    // replay agrees since hgraph 0.9.39, which settles an evaluation's
    // writes before it wakes a subscriber (hgraph#2198).
    Replay::both({
        {{add, Replay::Invalidate{}}, std::nullopt, std::nullopt},
        {{seed}, seed, D{seed, {}}},
        {{Replay::Invalidate{}, changed}, changed, D{changed, {}}},
        {{Replay::Invalidate{}}, std::nullopt, std::nullopt},
        {{add, remove}, V{}, D{}},
        {{Replay::Invalidate{}, add, remove}, V{}, D{}},
    });

    Replay::both({
        {{add, remove}, V{}, D{}},
        {{add, V{}}, V{}, std::nullopt},
        {{seed}, seed, D{seed, {}}},
        {{add, remove}, seed, std::nullopt},
        {{add, seed}, seed, D{seed, {}}},
        {{D{{}, {1}}, update}, changed, update},
        {{D{{}, {1}}, update}, changed, update},
        {{add, update, remove}, changed, update},
        {{add, remove, update}, changed, update},
        {{update, D{{}, {1}}, D{{{1, {1, 10}}}, {}}}, seed, D{{{1, {1, 10}}}, {}}},
        {{Replay::Invalidate{}, add, remove}, V{}, D{{}, {1, 2}}},
        {{add, remove, add}, V{{8, {8, 80}}}, add},
        {{Replay::Invalidate{}, seed}, seed, D{seed, {8}}},
        {{Replay::Invalidate{}, update}, V{{1, {1, 11}}}, D{update.updated, {2}}},
        {{add, Replay::Invalidate{}}, std::nullopt, std::nullopt},
        {{add, remove}, V{}, D{}},
    });
}

TEST_CASE("direct scalar dictionary writes settle before subscribers wake (SET-1, END-4, END-5)") {
    using Replay = DictionaryReplay<IntBookSchema>;
    using D = Replay::Delta;
    using V = Replay::Value;
    const V seed{{1, 10}};
    const V changed{{1, 11}};
    // Restoring the same keys leaves the key set quiet, and a publication
    // invalidated in the same evaluation wakes no one (hgraph#2198).
    Replay::both({
        {{seed, Replay::Invalidate{}}, std::nullopt, std::nullopt},
        {{seed}, seed, D{seed, {}}},
        {{Replay::Invalidate{}, changed}, changed, D{changed, {}}},
        {{Replay::Invalidate{}}, std::nullopt, std::nullopt},
    });
}

TEST_CASE("nested dictionary replay on the SDK (TIME-7, TYPE-16, END-3, END-4, TST-5)") {
    using Replay = DictionaryReplay<hgraph::TSD<i64, IntBookSchema>>;
    using D = Replay::Delta;
    using V = Replay::Value;
    const D add{{{8, IntBookDelta{{{80, 8}}, {}}}}, {}};
    const D remove{{}, {8}};
    const V seed{{1, {{10, 100}}}, {2, {}}};
    const D initial{{{1, IntBookDelta{{{10, 100}}, {}}}, {2, {}}}, {}};
    const D update{{{1, IntBookDelta{{{12, 200}}, {}}}}, {}};
    const D drop{{{1, IntBookDelta{{}, {12}}}}, {}};
    const V changed{{1, {{12, 200}}}, {2, {}}};
    const D replace{{{1, IntBookDelta{{{12, 200}}, {10}}}}, {}};
    const Replay::Step seeded{{seed}, seed, initial};
    Replay::both({
        {{add, remove}, V{}, D{}},
        seeded,
        {{add, remove}, seed, std::nullopt},
        {{update, drop}, seed, std::nullopt},
        {{add, update, remove}, V{{1, {{10, 100}, {12, 200}}}, {2, {}}}, update},
        {{Replay::Invalidate{}}, std::nullopt, std::nullopt},
        {{add, remove}, V{}, D{}},
    });

    // #1070: run identical commands with the required staged result and
    // pin each difference in the direct SDK result.
    const auto compare = [&](const Replay::Step& staged, const V& direct_value, const D& direct_delta) {
        Replay::check<true>({seeded, staged});
        Replay::check<false>({seeded, {staged.writes, direct_value, direct_delta}});
    };
    // Restoring a held empty child directly wakes and records an empty delta.
    compare({{D{{}, {2}}, D{{{2, {}}}, {}}}, seed, std::nullopt}, seed, D{});
    // Direct restore drops the old key 10 and names its removal (#2227).
    Replay::both({seeded, {{D{{}, {1}}, update}, changed, replace}});
    // Direct invalidation and republication updates the unchanged empty
    // sibling. The key-set subscriber stays quiet since hgraph 0.9.39
    // (SET-1, hgraph#2198).
    const Replay::Step restore{{Replay::Invalidate{}, changed}, changed, replace};
    Replay::check<true>({seeded, restore});
    const D with_sibling{{{1, IntBookDelta{{{12, 200}}, {10}}}, {2, {}}}, {}};
    Replay::check<false>({seeded, {restore.writes, changed, with_sibling}});
}

// ---- A set's direct replay vs KeyedEvaluation (TIME-7, END-3) ---------------

enum class SetReplayCase {
    UnheldAddRemove,
    HeldRemoveRestore,
    UnsetAddRemove,
    WholeAfterDelta,
};

template <class Out>
void emit_set_replay_case(SetReplayCase scenario, i64 step, Out& out) {
    switch (scenario) {
    case SetReplayCase::UnheldAddRemove:
        if (step == 1) {
            hglrt::keyed_publish(out, Members{5});
        } else if (step == 2) {
            hglrt::keyed_publish(out, MembersDelta{{8}, {}});
            hglrt::keyed_publish(out, MembersDelta{{}, {8}});
        }
        break;
    case SetReplayCase::HeldRemoveRestore:
        if (step == 1) {
            hglrt::keyed_publish(out, Members{5});
        } else if (step == 2) {
            hglrt::keyed_publish(out, MembersDelta{{}, {5}});
            hglrt::keyed_publish(out, MembersDelta{{5}, {}});
        }
        break;
    case SetReplayCase::UnsetAddRemove:
        if (step == 1 || step == 2) {
            hglrt::keyed_publish(out, MembersDelta{{8}, {}});
            hglrt::keyed_publish(out, MembersDelta{{}, {8}});
        }
        break;
    case SetReplayCase::WholeAfterDelta:
        if (step == 1) {
            hglrt::keyed_publish(out, Members{5});
        } else if (step == 2) {
            hglrt::keyed_publish(out, MembersDelta{{8}, {}});
            hglrt::keyed_publish(out, Members{5});
        }
        break;
    }
}

SetReplayCase active_set_replay_case = SetReplayCase::UnheldAddRemove;
std::vector<Seen<Members, MembersDelta>> set_direct_seen;
std::vector<Seen<Members, MembersDelta>> set_relay_seen;
std::vector<bool> set_staged_modified;

struct DirectSetReplayWriter {
    static constexpr auto name = "test::direct_set_replay_writer";

    static void eval(hgraph::In<"step", hgraph::TS<i64>> step, hgraph::Out<MembersSchema> out) {
        emit_set_replay_case(active_set_replay_case, step.value(), out);
    }
};

struct StagedSetReplayWriter {
    static constexpr auto name = "test::staged_set_replay_writer";

    static void eval(hgraph::In<"step", hgraph::TS<i64>> step, hgraph::Out<MembersSchema> out) {
        hglrt::KeyedEvaluation<decltype(out)> staged{out};
        staged.run([&](auto& out_) {
            emit_set_replay_case(active_set_replay_case, step.value(), out_);
            if (step.value() != 1) {
                // TIME-7: an evaluation that leaves the set as it was marks
                // nothing modified and stages no delta.
                set_staged_modified.push_back(hglrt::fn_modified(out_));
            }
        });
    }
};

struct SetReplayDirectWatcher {
    static constexpr auto name = "test::set_replay_direct_watcher";

    static void eval(hgraph::In<"members", MembersSchema, hgraph::InputValidity::Unchecked> members,
                     hgraph::DateTime now) {
        set_direct_seen.push_back(seen_of(now, members));
    }
};

struct SetReplayDeltaRelay {
    static constexpr auto name = "test::set_replay_delta_relay";

    static void eval(hgraph::In<"members", MembersSchema> members, hgraph::Out<MembersSchema> out) {
        hglrt::keyed_publish(out, hglrt::fn_delta_value(members));
    }
};

struct SetReplayRelayWatcher {
    static constexpr auto name = "test::set_replay_relay_watcher";

    static void eval(hgraph::In<"members", MembersSchema, hgraph::InputValidity::Unchecked> members,
                     hgraph::DateTime now) {
        set_relay_seen.push_back(seen_of(now, members));
    }
};

struct SetReplayObservations {
    std::vector<Seen<Members, MembersDelta>> direct;
    std::vector<Seen<Members, MembersDelta>> relay;
};

template <class Writer>
SetReplayObservations run_set_replay(SetReplayCase scenario, const Dense<i64>& steps) {
    active_set_replay_case = scenario;
    set_direct_seen.clear();
    set_relay_seen.clear();
    set_staged_modified.clear();
    (void)hglrt::testing::run([&](hgraph::Wiring& wiring, datetime) {
        const auto produced = hgraph::wire<Writer>(wiring, replayed(wiring, steps));
        hgraph::wire<SetReplayDirectWatcher>(wiring, produced);
        hgraph::wire<SetReplayRelayWatcher>(wiring, hgraph::wire<SetReplayDeltaRelay>(wiring, produced));
    });
    return {set_direct_seen, set_relay_seen};
}

TEST_CASE("KeyedEvaluation keeps a set whose evaluation leaves it unchanged silent (TIME-7)") {
    // TIME-7: "Where the collection is already valid the delta that names no
    // change is no tick: it marks nothing `modified`, wakes no subscriber,
    // and a trace records nothing for it". Staging nets per-member deltas, so
    // an addition and its removal, a withdrawal and its restore, and a whole
    // write that restores the held membership leave the set untouched and
    // wake neither a direct subscriber nor a delta relay.
    {
        const auto staged =
            run_set_replay<StagedSetReplayWriter>(SetReplayCase::UnheldAddRemove, Dense<i64>{1, 2});
        const std::vector<Seen<Members, MembersDelta>> silent{
            {start, true, true, Members{5}, MembersDelta{{5}, {}}},
        };
        CHECK(staged.direct == silent);
        CHECK(staged.relay == silent);
        CHECK(set_staged_modified == std::vector<bool>{false});
    }
    {
        const auto staged =
            run_set_replay<StagedSetReplayWriter>(SetReplayCase::HeldRemoveRestore, Dense<i64>{1, 2});
        const std::vector<Seen<Members, MembersDelta>> silent{
            {start, true, true, Members{5}, MembersDelta{{5}, {}}},
        };
        CHECK(staged.direct == silent);
        CHECK(staged.relay == silent);
        CHECK(set_staged_modified == std::vector<bool>{false});
    }
    {
        const auto staged =
            run_set_replay<StagedSetReplayWriter>(SetReplayCase::UnsetAddRemove, Dense<i64>{1, 2});
        const std::vector<Seen<Members, MembersDelta>> valid_empty_once{
            {start, true, true, Members{}, MembersDelta{}},
        };
        CHECK(staged.direct == valid_empty_once);
        CHECK(staged.relay == valid_empty_once);
        CHECK(set_staged_modified == std::vector<bool>{false});
    }
    {
        const auto staged =
            run_set_replay<StagedSetReplayWriter>(SetReplayCase::WholeAfterDelta, Dense<i64>{1, 2});
        const std::vector<Seen<Members, MembersDelta>> silent{
            {start, true, true, Members{5}, MembersDelta{{5}, {}}},
        };
        CHECK(staged.direct == silent);
        CHECK(staged.relay == silent);
        CHECK(set_staged_modified == std::vector<bool>{false});
    }
}

TEST_CASE("direct replay and KeyedEvaluation both stay silent on set cancellation (TIME-7)") {
    // Up to hgraph 0.9.36 a direct replay marked the set modified and woke
    // direct subscribers with an empty delta when same-cycle writes cancelled.
    // hgraph 0.9.39 leaves it quiet (hgraph#2188).
    const auto expect_silent = [](SetReplayCase scenario,
                                  const std::vector<Seen<Members, MembersDelta>>& silent) {
        const auto direct = run_set_replay<DirectSetReplayWriter>(scenario, Dense<i64>{1, 2});
        const auto staged = run_set_replay<StagedSetReplayWriter>(scenario, Dense<i64>{1, 2});
        CHECK(staged.direct == silent);
        CHECK(staged.relay == silent);
        CHECK(direct.direct == silent);
        CHECK(direct.relay == silent);
    };

    const std::vector<Seen<Members, MembersDelta>> held_once{
        {start, true, true, Members{5}, MembersDelta{{5}, {}}},
    };
    expect_silent(SetReplayCase::UnheldAddRemove, held_once);
    expect_silent(SetReplayCase::HeldRemoveRestore, held_once);
    expect_silent(SetReplayCase::WholeAfterDelta, held_once);
    expect_silent(SetReplayCase::UnsetAddRemove, {{start, true, true, Members{}, MembersDelta{}}});
}

// The generated code sets the HGL file and line at each read.
void read_whole_book_at_hgl_source(const TupleBookInput& book) {
#line 12 "demo/dictionary_reads.hgl"
    (void)hglrt::keyed_value(book);
}

void read_tuple_entry_at_hgl_source(const TupleBookInput& book) {
#line 18 "demo/dictionary_reads.hgl"
    (void)hglrt::keyed_entry_value(book, "A");
}

hglrt::result<TupleEntry> read_tuple_result_at_hgl_source(const TupleBookInput& book) {
#line 23 "demo/dictionary_reads.hgl"
    return hglrt::keyed_entry_result(book, "A");
}

} // namespace
