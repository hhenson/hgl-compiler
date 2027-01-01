// Unit tests of a dictionary whose entries are tuples, lists or atomics of a list
// (keyed.h): each entry published and read through its own form, on nodes written
// by hand as the compiler writes them, in simulation.
#include "keyed_seen.h"

#include <optional>
#include <string_view>
#include <tuple>
#include <type_traits>
#include <utility>
#include <vector>

using namespace hglrt_keyed_test;

namespace {

using hglrt::i64;
using hglrt::str;
using hglrt::testing::Dense;

using hglrt_test::replayed;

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
                                                    ? hglrt::delta_t<TupleEntry>{{3, std::nullopt}}
                                                    : hglrt::delta_t<TupleEntry>{{std::nullopt, 8}};
        hglrt::publish(out, Delta{{{"A", part}}, {}});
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
            // TIME-1, ERR-14: the dictionary is valid but its entry is incomplete.
            REQUIRE(hglrt::fn_valid(book));
            const auto whole = hglrt::checked_whole<hglrt::read_as::result>(book);
            REQUIRE_FALSE(whole.has_value());
            CHECK(whole.error().code == "value.unset_read");
            CHECK(whole.error().message == "a dictionary read whole has an incomplete entry");
            // COLL-1, COLL-2: a question that copies nothing fails as the read does.
            CHECK(hglrt_test::code_raised([&] { (void)hglrt::readable_input(book); }) == "value.unset_read");
            const auto check_location = [&](auto read, unsigned line) {
                try {
                    read(book);
                    FAIL("expected an unset read");
                } catch (const hglrt::Failure& failure) {
                    CHECK(failure.error().code == "value.unset_read");
                    if (line == 12) {
                        CHECK(failure.error().message == whole.error().message);
                    }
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
            const auto asked = hglrt::readable_input(book);
            CHECK(hglrt::len_input(asked) == 1);
            CHECK(hglrt::has_input(asked, "A"));
            CHECK_FALSE(hglrt::in_input("B", asked));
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

// TYPE-6, TYPE-9, TYPE-16: opaque scalar storage must not appear in a
// dictionary's HGL value or its delta. A list stands in for a whole chain
// here so its ordinary delta, like a chain's, differs from its atomic one.
using OpaqueBook = hgraph::TSD<str, hgraph::TS<hglrt::configured<Row>>>;
static_assert(std::is_same_v<hglrt::schema_value_t<OpaqueBook>, Rows>);
static_assert(std::is_same_v<hglrt::endpoint_read<OpaqueBook>::delta_type, hglrt::dict_delta<str, Row, Row>>);

/// Each entry publishes as a list does (TYPE-16), not as hgraph's delta of one.
struct WriteRows {
    static constexpr auto name = "test::write_rows";
    static inline int evaluations = 0;
    static inline int refused = 0;

    static void eval(hgraph::In<"step", hgraph::TS<i64>> step, hgraph::Out<RowsSchema> out) {
        const auto change = [&](RowDelta delta) { hglrt::publish(out, RowsDelta{{{"a", std::move(delta)}}, {}}); };
        switch (step.value()) {
        case 0:
            hglrt::publish(out, RowsDelta{{}, {"z"}});
            break;
        case 1:
            hglrt::publish(out, Rows{{"a", {1, 2, 3}}, {"b", {4}}});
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
            hglrt::publish(out, RowsDelta{{}, {"a"}});
            change(RowDelta{.updated = {{0, 9}}});
            break;
        case 5:
            hglrt::publish(out, Rows{{"a", {9}}});
            break;
        case 6:
            hglrt::publish(out, RowsDelta{{}, {"z"}});
            break;
        default:
            try {
                change(RowDelta{.updated = {{-1, 1}}});
                FAIL("expected a failed write");
            } catch (const hglrt::Failure& failure) {
                CHECK(failure.error().code == "value.index_out_of_range");
                ++refused;
            }
        }
        ++evaluations;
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
        rows_seen.push_back({step.value(), hglrt::checked_whole(rows), hglrt::fn_delta_value(rows)});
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
    WriteRows::evaluations = 0;
    WriteRows::refused = 0;
    rows_seen.clear();
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, datetime) {
        const auto step = replayed(wiring, Dense<i64>{1, 7});
        // The graph leaves out a writer that nothing reads.
        hgraph::wire<ReadRows>(wiring, step, hgraph::wire<WriteRows>(wiring, step));
    });
    CHECK(WriteRows::evaluations == 2);
    CHECK(WriteRows::refused == 1);
    // The refused write wakes no reader.
    REQUIRE(rows_seen.size() == 1);
    CHECK(rows_seen[0].step == 1);
}

/// Step 0 gives an absent key a list of two positions and no value, to the output itself
/// or, where `Staged`, to an evaluation that holds the writes. Step 1 writes nothing.
template <bool Staged>
struct WriteLengthOnly {
    static constexpr auto name = "test::write_length_only";
    static inline int evaluations = 0;

    static void eval(hgraph::In<"step", hgraph::TS<i64>> step, hgraph::Out<RowsSchema> out) {
        if (step.value() == 0) {
            const auto write = [](auto& to) {
                hglrt::publish(to, RowsDelta{{{"a", RowDelta{.size_modified = 2}}}, {}});
            };
            if constexpr (Staged) {
                hglrt::KeyedEvaluation<decltype(out)>{out}.run(write);
            } else {
                write(out);
            }
        }
        REQUIRE(out.contains(str{"a"}));
        const auto row = out[str{"a"}];
        REQUIRE(row.size() == 2);
        CHECK_FALSE(hglrt::fn_valid(row[std::size_t{0}]));
        CHECK_FALSE(hglrt::fn_valid(row[std::size_t{1}]));
        // END-7: no entry holds a value.
        CHECK_FALSE(hglrt::fn_valid(out));
        ++evaluations;
    }
};

/// A reader that reads nothing, without which the graph leaves the writer out.
struct HoldRows {
    static constexpr auto name = "test::hold_rows";

    static void eval(hgraph::In<"rows", RowsSchema, hgraph::InputValidity::Unchecked>) {}
};

TEST_CASE_TEMPLATE("a list given only a length keeps its new key and its length (TYPE-16, END-7)", Writer,
                   WriteLengthOnly<false>, WriteLengthOnly<true>) {
    Writer::evaluations = 0;
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, datetime) {
        hgraph::wire<HoldRows>(wiring, hgraph::wire<Writer>(wiring, replayed(wiring, Dense<i64>{0, 1})));
    });
    CHECK(Writer::evaluations == 2);
}

// ---- The work of a read of entries with parts (#5348) -----------------------

struct WideRow {
    using schema = hgraph::TSL<hgraph::TS<i64>>;
    static constexpr auto name = "test::write_wide_rows";
    static Row whole(i64 key) { return Row{key}; }
    static RowDelta change() { return RowDelta{.updated = {{0, 7}}}; }
};

std::size_t wide_row_reads = 0;

struct ReadWideRows {
    static constexpr auto name = "test::read_wide_rows";

    static void eval(hgraph::In<"step", hgraph::TS<i64>> step, hgraph::In<"rows", Wide<WideRow>> rows) {
        ++wide_row_reads;
        const WideStep did{step.value()};
        const auto delta = work_of([&] {
            const auto change = hglrt::fn_delta_value(rows);
            CHECK(change.updated.size() == did.changed);
            CHECK(change.removed.size() == did.removed);
        });
        CHECK(delta.slots >= did.changed + did.removed);
        if (step.value() != 0) {
            // An entry with a list takes several walks: whether the dictionary holds
            // a value and changed, its updates, and the keys that lost a value. Each
            // goes to what changed, or stops at the first entry that answers it.
            CHECK(delta.slots <= 32);
            CHECK(delta.probes <= 32);
        }
    }
};

TEST_CASE("a delta of entries with lists walks what changed, its removals included (END-3, TIME-7)") {
    wide_row_reads = 0;
    run_wide<ReadWideRows, WideRow>();
    CHECK(wide_row_reads == 4);
}

constexpr std::size_t long_row = 500;

/// A row that a tuple holds beside a number.
using RowPairSchema =
    hgraph::UnNamedTSB<hgraph::Field<"0", hgraph::TSL<hgraph::TS<i64>>>, hgraph::Field<"1", hgraph::TS<i64>>>;
using RowPairsSchema = hgraph::TSD<str, RowPairSchema>;

/// Step 0 publishes a long row. Step 1 puts a position past its end, which leaves
/// positions with no value.
struct WriteLongRow {
    static constexpr auto name = "test::write_long_row";

    static void eval(hgraph::In<"step", hgraph::TS<i64>> step, hgraph::Out<RowsSchema> out) {
        if (step.value() == 0) {
            hglrt::publish(out, Rows{{"a", Row(long_row, 1)}});
        } else {
            hglrt::publish(out, RowsDelta{{{"a", RowDelta{.updated = {{600, 1}}}}}, {}});
        }
    }
};

struct WriteLongPair {
    static constexpr auto name = "test::write_long_pair";

    static void eval(hgraph::In<"step", hgraph::TS<i64>>, hgraph::Out<RowPairsSchema> out) {
        hglrt::schema_value_t<RowPairsSchema> pairs;
        pairs.insert_or_assign(str{"a"}, std::tuple<Row, i64>{Row(long_row, 1), 2});
        hglrt::publish(out, pairs);
    }
};

/// The questions to `book`, whose one entry `key` has `samples` values in a list or
/// a window.
template <class E, class K>
void check_asked(const E& book, const K& key, std::size_t samples) {
    const auto work = work_of([&] {
        const auto asked = hglrt::readable_input(book);
        CHECK(hglrt::len_input(asked) == 1);
        CHECK(hglrt::has_input(asked, key));
    });
    CHECK(work.copies == 0);
    CHECK(work.probes == 1);
    // The counts see a read of the whole.
    CHECK(work_of([&] { (void)hglrt::checked_whole(book); }).copies == samples + 1);
}

/// The same where the entry has no whole value (TIME-1): the check fails as the
/// read does, and copies nothing.
template <class E>
void check_refused(const E& book) {
    CHECK(hglrt_test::code_raised([&] { (void)hglrt::checked_whole(book); }) == "value.unset_read");
    const auto work = work_of([&] {
        CHECK(hglrt_test::code_raised([&] { (void)hglrt::readable_input(book); }) == "value.unset_read");
    });
    CHECK(work.copies == 0);
}

std::size_t long_reads = 0;

struct AskLongRow {
    static constexpr auto name = "test::ask_long_row";

    static void eval(hgraph::In<"step", hgraph::TS<i64>> step, hgraph::In<"rows", RowsSchema> rows) {
        ++long_reads;
        if (step.value() == 0) {
            check_asked(rows, str{"a"}, long_row);
        } else {
            check_refused(rows);
        }
    }
};

struct AskLongPair {
    static constexpr auto name = "test::ask_long_pair";

    static void eval(hgraph::In<"pairs", RowPairsSchema> pairs) {
        ++long_reads;
        check_asked(pairs, str{"a"}, long_row);
    }
};

TEST_CASE("a question about a dictionary copies no list of an entry (COLL-1, COLL-2, TIME-1)") {
    long_reads = 0;
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, datetime) {
        const auto step = replayed(wiring, Dense<i64>{0, 1});
        hgraph::wire<AskLongRow>(wiring, step, hgraph::wire<WriteLongRow>(wiring, step));
        hgraph::wire<AskLongPair>(wiring, hgraph::wire<WriteLongPair>(wiring, replayed(wiring, Dense<i64>{0})));
    });
    CHECK(long_reads == 3);
}

using SamplesSchema = hgraph::TSD<i64, hgraph::TSW<i64, 4, 2>>;

struct WriteSamples {
    static constexpr auto name = "test::write_samples";

    static void eval(hgraph::In<"tick", hgraph::TS<i64>> tick, hgraph::Out<SamplesSchema> out) {
        out[1].push(tick.value());
    }
};

std::size_t sample_reads = 0;

struct AskSamples {
    static constexpr auto name = "test::ask_samples";

    static void eval(hgraph::In<"book", SamplesSchema> book) {
        ++sample_reads;
        if (sample_reads == 1) {
            // TYPE-11: one sample is below the window's minimum.
            check_refused(book);
        } else {
            check_asked(book, i64{1}, sample_reads);
        }
    }
};

TEST_CASE("a question about a dictionary copies no sample of a window entry (COLL-1, COLL-2, TYPE-11)") {
    sample_reads = 0;
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, datetime) {
        hgraph::wire<AskSamples>(wiring,
                                 hgraph::wire<WriteSamples>(wiring, replayed(wiring, Dense<i64>{5, 6, 7})));
    });
    CHECK(sample_reads == 3);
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
            hglrt::publish(out, WholeRows{{"a", Row{1, 2}}, {"b", std::nullopt}});
            break;
        case 1:
            hglrt::publish(out, WholeRowsDelta{{{"a", WholeRowDelta::of(std::nullopt)}}, {}});
            break;
        case 2: {
            // TIME-7: writes that cancel in one evaluation publish nothing.
            hglrt::KeyedEvaluation<decltype(out)> evaluation{out};
            evaluation.run([](auto& staged) {
                hglrt::publish(staged, WholeRowsDelta{{{"c", WholeRowDelta{Row{3}}}}, {}});
                hglrt::publish(staged, WholeRowsDelta{{}, {"c"}});
            });
            break;
        }
        default:
            hglrt::publish(out, WholeRowsDelta{{{"a", WholeRowDelta{Row{1, 2}}}}, {"b"}});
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
        whole_rows_seen.push_back({hglrt::checked_whole(rows), hglrt::fn_delta_value(rows)});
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

// The generated code sets the HGL file and line at each read.
void read_whole_book_at_hgl_source(const TupleBookInput& book) {
#line 12 "demo/dictionary_reads.hgl"
    (void)hglrt::checked_whole(book);
}

void read_tuple_entry_at_hgl_source(const TupleBookInput& book) {
#line 18 "demo/dictionary_reads.hgl"
    (void)hglrt::checked_whole(hglrt::keyed_child(book, "A"));
}

hglrt::result<TupleEntry> read_tuple_result_at_hgl_source(const TupleBookInput& book) {
#line 23 "demo/dictionary_reads.hgl"
    return hglrt::checked_whole<hglrt::read_as::result>(hglrt::keyed_child(book, "A"));
}

} // namespace
