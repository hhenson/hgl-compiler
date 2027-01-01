// Unit tests of the temporal form of a set and of a dictionary (keyed.h), on
// nodes written by hand as the compiler writes them, with hgraph's front end
// for generated code alone, each run in an hgraph graph in simulation. A
// writer publishes what its command says, and a reader, which requires
// nothing valid, keeps what it saw in each evaluation in a list of the
// test's.
#include "keyed_seen.h"

#include <optional>
#include <string>
#include <tuple>
#include <utility>
#include <vector>

using namespace hglrt_keyed_test;

namespace {

using hglrt::i64;
using hglrt::str;
using hglrt::testing::Dense;

using Members = hglrt::set<i64>;
using MembersDelta = hglrt::set_delta<i64>;
using Book = hglrt::dict<str, i64>;
using BookDelta = hglrt::dict_delta<str, i64>;
using MembersSchema = hgraph::TSS<i64>;
using BookSchema = hgraph::TSD<str, hgraph::TS<i64>>;

using hglrt_test::start;

using hglrt_test::replayed;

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
            hglrt::publish(out, MembersDelta{});
            break;
        case 1:
            hglrt::publish(out, Members{1});
            break;
        case 2:
            hglrt::publish(out, Members{1, 2});
            break;
        case 3:
            hglrt::publish(out, MembersDelta{{}, {9}});
            break;
        case 4:
            hglrt::fn_invalidate(out);
            break;
        case 5:
            hglrt::publish(out, MembersDelta{{2, 3}, {}});
            hglrt::publish(out, MembersDelta{{}, {1, 2}});
            break;
        case 6:
            hglrt::publish(out, Members{});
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

// ---- The work of a read (#5348) --------------------------------------------

using Wide = hgraph::TSD<i64, hgraph::TS<i64>>;

constexpr i64 wide = 2000;

/// Step 0 publishes `wide` entries. Each later step updates the one of its
/// number, and a step below zero removes one.
struct WriteWide {
    static constexpr auto name = "test::write_wide";

    static void eval(hgraph::In<"step", hgraph::TS<i64>> step, hgraph::Out<Wide> out) {
        using Delta = hglrt::dict_delta<i64, i64>;
        if (step.value() == 0) {
            hglrt::dict<i64, i64> all;
            for (i64 key = 0; key < wide; ++key) {
                all.insert_or_assign(key, key);
            }
            hglrt::publish(out, all);
        } else if (step.value() > 0) {
            hglrt::publish(out, Delta{{{step.value(), 7}}, {}});
        } else {
            hglrt::publish(out, Delta{{}, {-step.value()}});
        }
    }
};

std::size_t wide_reads = 0;

struct ReadWide {
    static constexpr auto name = "test::read_wide";

    static void eval(hgraph::In<"step", hgraph::TS<i64>> step, hgraph::In<"book", Wide> book) {
        ++wide_reads;
        const bool removes = step.value() < 0;
        const std::size_t removed = removes ? 1 : 0;
        const std::size_t changed = step.value() == 0 ? static_cast<std::size_t>(wide) : 1 - removed;
        const i64 held = removes ? wide - 1 : wide;

        const auto delta = work_of([&] {
            const auto change = hglrt::fn_delta_value(book);
            CHECK(change.updated.size() == changed);
            CHECK(change.removed.size() == removed);
        });
        // One walk takes the changes and one the removals. The slot of a removed
        // key can still be marked as changed.
        CHECK(delta.slots >= changed + removed);
        CHECK(delta.slots <= changed + 2 * removed);
        CHECK(delta.probes == 0);
        CHECK(delta.copies == 0);

        // hgraph has no count of the entries that hold a value: each slot is
        // looked at, and no entry is copied.
        const auto length =
            work_of([&] { CHECK(hglrt::len_input(hglrt::readable_input(book)) == held); });
        CHECK(length.slots >= static_cast<std::size_t>(held));
        CHECK(length.probes == 0);
        CHECK(length.copies == 0);

        const auto lookup = work_of([&] {
            CHECK(hglrt::has_input(hglrt::readable_input(book), 5));
            CHECK_FALSE(hglrt::in_input(wide, hglrt::readable_input(book)));
        });
        // Each question is one lookup, and none walks the slots.
        CHECK(lookup.probes == 2);
        CHECK(lookup.slots == 0);
        CHECK(lookup.copies == 0);

        // The counts see a read of the whole.
        const auto whole = work_of([&] { (void)hglrt::checked_whole(book); });
        CHECK(whole.copies == static_cast<std::size_t>(held));
    }
};

TEST_CASE("a read of a dictionary's change looks at the changed slots, and a question copies no entry "
          "(END-3, COLL-1, COLL-2)") {
    wide_reads = 0;
    (void)hglrt::testing::run([&](hgraph::Wiring& wiring, datetime) {
        const auto steps = replayed(wiring, Dense<i64>{0, 1, wide - 1, -3});
        hgraph::wire<ReadWide>(wiring, steps, hgraph::wire<WriteWide>(wiring, steps));
    });
    CHECK(wide_reads == 4);
}

struct AskMembers {
    static constexpr auto name = "test::ask_members";

    static void eval(hgraph::In<"members", MembersSchema> members) {
        const auto work = work_of([&] {
            const auto asked = hglrt::readable_input(members);
            CHECK(hglrt::len_input(asked) == 2);
            CHECK(hglrt::has_input(asked, 2));
            CHECK_FALSE(hglrt::in_input(3, asked));
        });
        CHECK(work.probes == 2);
        CHECK(work.slots == 0);
        CHECK(work.copies == 0);
    }
};

TEST_CASE("a question about a set input copies no member (COLL-1, COLL-3, COLL-6)") {
    (void)hglrt::testing::run([&](hgraph::Wiring& wiring, datetime) {
        hgraph::wire<AskMembers>(wiring, hgraph::wire<WriteMembers>(wiring, replayed(wiring, Dense<i64>{2})));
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
            hglrt::publish(out, BookDelta{});
            break;
        case 1:
            hglrt::publish(out, BookDelta{{{"A", 7}}, {}});
            break;
        case 2:
            hglrt::publish(out, BookDelta{{{"A", 9}}, {}});
            break;
        case 3:
            hglrt::publish(out, BookDelta{{}, {"B"}});
            break;
        case 4:
            hglrt::fn_invalidate(out);
            break;
        case 5:
            hglrt::publish(out, Book{});
            break;
        case 6:
            hglrt::publish(out, Book{{"A", 7}});
            break;
        case 7:
            hglrt::publish(out, Book{{"bid", 10}, {"ask", 12}});
            break;
        case 8:
            hglrt::publish(out, Book{{"bid", 11}});
            break;
        case 9:
            hglrt::publish(out, BookDelta{{}, {"A"}});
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

using SplitReferences = hgraph::TSD<str, hgraph::TS<hgraph::TimeSeriesReference>>;

struct ReadSplitReferences {
    static constexpr auto name = "test::read_split_references";
    static inline std::vector<std::pair<bool, bool>> seen;

    static void eval(hgraph::In<"split", SplitReferences, hgraph::InputValidity::Unchecked> split) {
        const hgraph::TSDInputView& entries = split;
        seen.emplace_back(entries.valid(), entries.empty());
    }
};

TEST_CASE("a reference split distinguishes invalidation from an empty publication (MAP-7, SET-1, TIME-7)") {
    ReadSplitReferences::seen.clear();
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, datetime) {
        const auto commands = replayed(wiring, Dense<i64>{1, 4, 5, 1, 4, 1});
        const auto book = hgraph::wire<WriteBook>(wiring, commands);
        const auto split = hglrt::map_split_references(wiring, book.erased());
        hgraph::wire<ReadSplitReferences>(wiring, hgraph::Port<SplitReferences>{wiring, split});
    });
    CHECK(ReadSplitReferences::seen == std::vector<std::pair<bool, bool>>{
        {true, false}, {false, true}, {true, true}, {true, false}, {false, true}, {true, false}});
}

// ---- The dictionary that a split set reads as ---------------------------------

/// What a reader of the dictionary of the form `Schema` saw.
template <class Schema>
using SeenSplit = Seen<typename hglrt::keyed_form<Schema>::type,
                       hglrt::delta_t<typename hglrt::keyed_form<Schema>::type>>;

template <class Schema>
struct ReadSplit {
    static constexpr auto name = "test::read_split";
    static inline std::vector<SeenSplit<Schema>> seen;

    static void eval(hgraph::In<"members", Schema, hgraph::InputValidity::Unchecked> members, hgraph::DateTime now) {
        seen.push_back(seen_of(now, members));
    }
};

/// What a reader saw of the set that `Writer` publishes by `commands`, split
/// into the dictionary of the form `Schema`.
template <class Schema, class Writer>
std::vector<SeenSplit<Schema>> watch_split(const Dense<i64>& commands) {
    ReadSplit<Schema>::seen.clear();
    (void)hglrt::testing::run([&](hgraph::Wiring& wiring, datetime) {
        const auto members = hgraph::wire<Writer>(wiring, replayed(wiring, commands));
        const auto split = hglrt::map_members<Schema>(wiring, members.erased());
        // Its keys and entries are a node's own, which a map can split as they are.
        CHECK(hglrt::key_sets_detail::owned_dictionary(split));
        hgraph::wire<ReadSplit<Schema>>(wiring, hgraph::Port<Schema>{wiring, split});
    });
    return ReadSplit<Schema>::seen;
}

using OwnMembers = hglrt::dict<i64, i64>;
using OwnMembersDelta = hglrt::dict_delta<i64, i64>;
using OwnMembersSchema = hgraph::TSD<i64, hgraph::TS<i64>>;

TEST_CASE("a split set reads as the dictionary of its members, each ticking as it enters (MAP-2, MAP-5, TIME-9)") {
    CHECK(watch_split<OwnMembersSchema, WriteMembers>(Dense<i64>{1, 2, 5, 4, 6, 1}) ==
          std::vector<Seen<OwnMembers, OwnMembersDelta>>{
              {start, true, true, OwnMembers{{1, 1}}, OwnMembersDelta{{{1, 1}}, {}}},
              {start + 1us, true, true, OwnMembers{{1, 1}, {2, 2}}, OwnMembersDelta{{{2, 2}}, {}}},
              {start + 2us, true, true, OwnMembers{{3, 3}}, OwnMembersDelta{{{3, 3}}, {1, 2}}},
              {start + 3us, false, false, std::nullopt, std::nullopt},
              {start + 4us, true, true, OwnMembers{}, OwnMembersDelta{}},
              {start + 5us, true, true, OwnMembers{{1, 1}}, OwnMembersDelta{{{1, 1}}, {}}},
          });
}

// ---- A set of sets, split ---------------------------------------------------

using Groups = hglrt::set<Members>;
using OwnGroups = hglrt::dict<Members, Members>;
using OwnGroupsDelta = hglrt::dict_delta<Members, Members>;
using OwnGroupsSchema = hgraph::TSD<Members, hgraph::TSS<i64>>;

/// `fn write_groups(command: i64) -> set<set<i64>>`, each whole: 1 `[[1, 2]]`,
/// 2 `[[1, 2], [3]]`, 3 `[[3]]`.
struct WriteGroups {
    static constexpr auto name = "test::write_groups";

    static void eval(hgraph::In<"command", hgraph::TS<i64>> command, hgraph::Out<hgraph::TSS<Members>> out) {
        Groups groups;
        if (command.value() < 3) {
            groups.insert(Members{2, 1});
        }
        if (command.value() > 1) {
            groups.insert(Members{3});
        }
        hglrt::publish(out, groups);
    }
};

TEST_CASE("a split set of sets has each of its sets as the entry of its own key (MAP-2, TYPE-1)") {
    const Members pair{1, 2};
    const Members three{3};
    OwnGroups first;
    first.emplace(pair, pair);
    OwnGroups both = first;
    both.emplace(three, three);
    OwnGroups last;
    last.emplace(three, three);
    OwnGroupsDelta enters;
    enters.updated.emplace(pair, MembersDelta{{1, 2}, {}});
    OwnGroupsDelta joins;
    joins.updated.emplace(three, MembersDelta{{3}, {}});
    OwnGroupsDelta leaves;
    leaves.removed.insert(pair);
    CHECK(watch_split<OwnGroupsSchema, WriteGroups>(Dense<i64>{1, 2, 3}) ==
          std::vector<Seen<OwnGroups, OwnGroupsDelta>>{
              {start, true, true, first, enters},
              {start + 1us, true, true, both, joins},
              {start + 2us, true, true, last, leaves},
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
            hglrt::publish(out, OptionalBook{{"A", 1}});
            break;
        case 2:
            hglrt::publish(out, OptionalBook{{"A", std::nullopt}});
            break;
        case 3:
            hglrt::publish(out, OptionalBook{{"A", 1}, {"B", std::nullopt}});
            break;
        case 4:
            hglrt::publish(out, OptionalBookDelta{{}, {"A"}});
            break;
        case 5:
            hglrt::publish(out, OptionalBookDelta{{{"A", NullableDelta{std::nullopt}}}, {}});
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
    if (const auto value = hglrt::checked_whole<hglrt::read_as::result>(hglrt::keyed_child(book, key)); value.has_value()) {
        seen.value = *value;
        CHECK(hglrt::checked_whole(hglrt::keyed_child(book, key)) == *value);
    } else {
        try {
            (void)hglrt::checked_whole(hglrt::keyed_child(book, key));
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
            (void)hglrt::checked_whole(members);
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
    CHECK(hglrt::testing::text_of(Members{2, 1}) == "{1, 2}");
    // EXPR-9, FMT-5: one member keeps its comma, and an empty one says which it is.
    CHECK(hglrt::testing::text_of(Members{3}) == "{3,}");
    CHECK(hglrt::testing::text_of(Members{}) == "{,}");
    CHECK(hglrt::testing::text_of(Book{}) == "{:}");
    CHECK(hglrt::testing::text_of(hglrt::dict<str, Members>{{"a", Members{}}, {"b", Members{1}}}) ==
          "{\"a\": {,}, \"b\": {1,}}");
    CHECK(hglrt::testing::text_of(Book{{"b", 2}, {"a", 1}}) == "{\"a\": 1, \"b\": 2}");
    CHECK(hglrt::testing::text_of(MembersDelta{{3}, {1}}) == "delta<set<i64>>(added: {3,}, removed: {1,})");
    CHECK(hglrt::testing::text_of(BookDelta{{{"a", 1}}, {"b"}}) ==
          "delta<dict<str, i64>>(updated: {\"a\": 1}, removed: {\"b\",})");
    // FMT-5: a property that is empty is left out.
    CHECK(hglrt::testing::text_of(MembersDelta{{1, 2}, {}}) == "delta<set<i64>>(added: {1, 2})");
    CHECK(hglrt::testing::text_of(MembersDelta{{}, {1}}) == "delta<set<i64>>(removed: {1,})");
    CHECK(hglrt::testing::text_of(MembersDelta{}) == "delta<set<i64>>()");
    CHECK(hglrt::testing::text_of(BookDelta{}) == "delta<dict<str, i64>>()");
}

} // namespace
