// Unit tests of what one evaluation makes of several writes to a set or a dictionary
// (keyed.h, `KeyedEvaluation`): the change it stages, and what a reader sees of the
// change it publishes, nested entries and `invalidate(out)` among them, in simulation.
#include "keyed_seen.h"

#include <optional>
#include <source_location>
#include <string>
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

/// TYPE-3: only the held pointer is needed to select the abstract value path.
struct AbstractEntry {
    hglrt::shared_held<hglrt::held_value> held_;
};

// TIME-7, END-5: publishing an abstract leaf through its own publisher
// still allows staging to cancel removal and restoration of an empty row.
using AbstractRow = hgraph::TSD<i64, hgraph::TS<AbstractEntry>>;
using AbstractRows = hgraph::TSD<i64, AbstractRow>;
static_assert(hglrt::keyed_detail::published_by_parts<AbstractRows>::value);
static_assert(hglrt::keyed_detail::is_staged_keyed_collection<AbstractRows>::value);

// ---- Staged KeyedEvaluation: all_valid within, one net change after (TIME-7) -

struct StagedBookStep {
    bool before_all_valid{};
    bool mid_all_valid{};
    bool after_all_valid{};
    bool after_modified{};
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
            hglrt::publish(out, initial);
            static_cast<void>(out[str{"bad"}]);
            return;
        }
        hglrt::KeyedEvaluation<decltype(out)> staged{out};
        StagedBookStep seen;
        staged.run([&](auto& out_) {
            seen.before_all_valid = hglrt::fn_all_valid(out_);
            if (step.value() == 1) {
                // Touching another key leaves the pre-existing invalid slot unresolved.
                hglrt::publish(out_, BookDelta{{{"tmp", 1}}, {}});
                seen.mid_all_valid = hglrt::fn_all_valid(out_);
                hglrt::publish(out_, BookDelta{{}, {"tmp"}});
                seen.after_all_valid = hglrt::fn_all_valid(out_);
            } else if (step.value() == 2) {
                // Removing the invalid slot flips all_valid to true while committing only that key.
                hglrt::publish(out_, BookDelta{{}, {"bad"}});
                seen.mid_all_valid = hglrt::fn_all_valid(out_);
                seen.after_all_valid = hglrt::fn_all_valid(out_);
            } else if (step.value() == 3) {
                // Sparse churn on an all-valid dictionary stays silent downstream.
                hglrt::publish(out_, BookDelta{{{"tmp", 9}}, {}});
                seen.mid_all_valid = hglrt::fn_all_valid(out_);
                hglrt::publish(out_, BookDelta{{}, {"tmp"}});
                seen.after_all_valid = hglrt::fn_all_valid(out_);
            }
        });
        // What the evaluation published, once it has ended.
        seen.after_modified = hglrt::fn_modified(out);
        if (auto change = hglrt::fn_delta_value_checked(out); change.has_value()) {
            seen.after_delta = *change;
        }
        staged_book_steps.push_back(std::move(seen));
    }
};

std::vector<datetime> staged_book_wakes;

struct StagedBookWatcher {
    static constexpr auto name = "test::staged_book_watcher";

    static void eval(hgraph::In<"book", BookSchema, hgraph::InputValidity::Unchecked>, hgraph::DateTime now) {
        staged_book_wakes.push_back(now);
    }
};

TEST_CASE("KeyedEvaluation reads all_valid of its staged writes and stays silent on cancellation (TIME-7, TIME-9)") {
    staged_book_steps.clear();
    staged_book_wakes.clear();
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, datetime) {
        hgraph::wire<StagedBookWatcher>(
            wiring, hgraph::wire<StagedBookWriter>(wiring, replayed(wiring, Dense<i64>{0, 1, 2, 3})));
    });
    REQUIRE(staged_book_steps.size() == 3);
    CHECK(staged_book_steps[0] == StagedBookStep{
        false, false, false, false, std::nullopt});
    // The key "bad" leaves with no value, so the delta names no loss (END-5).
    CHECK(staged_book_steps[1] == StagedBookStep{
        false, true, true, true, BookDelta{}});
    CHECK(staged_book_steps[2] == StagedBookStep{
        true, true, true, false, std::nullopt});
    // Steps 0 (seed) and 2 (remove "bad") wake downstream; cancelling steps 1 and 3 stay silent.
    CHECK(staged_book_wakes == std::vector<datetime>{start, start + 2us});
}

/// Counts the wakes of a reader of the schema `S`, and reads nothing.
template <class S>
struct WakeCounter {
    static constexpr auto name = "test::wake_counter";
    static inline int wakes = 0;

    static void eval(hgraph::In<"value", S, hgraph::InputValidity::Unchecked>) { ++wakes; }
};

/// How often a writer ran to its end, and how often its reader woke: a write that
/// cancels leaves the reader asleep, so the wakes do not count the evaluations.
struct Ran {
    int evaluations;
    int wakes;

    friend bool operator==(const Ran&, const Ran&) = default;
};

/// Runs `Writer`, whose result has the schema `S`, over `steps`. The graph leaves out
/// a writer that nothing reads, so it has a reader.
template <class S, class Writer>
Ran ran(const Dense<i64>& steps) {
    Writer::evaluations = 0;
    WakeCounter<S>::wakes = 0;
    (void)hglrt::testing::run([&steps](hgraph::Wiring& wiring, datetime) {
        hgraph::wire<WakeCounter<S>>(wiring, hgraph::wire<Writer>(wiring, replayed(wiring, steps)));
    });
    return {Writer::evaluations, WakeCounter<S>::wakes};
}

struct OptionalBookWriter {
    static constexpr auto name = "test::optional_book_writer";
    static inline int evaluations = 0;
    using Schema = hgraph::TSD<str, hgraph::TS<hgraph::Optional<i64>>>;

    static void eval(hgraph::In<"step", hgraph::TS<i64>> step, hgraph::Out<Schema> out) {
        if (step.value() == 0) {
            hglrt::publish(out, hglrt::dict<str, std::optional<i64>>{{"present", 3}});
            static_cast<void>(out[str{"absent"}]);
            ++evaluations;
            return;
        }
        CHECK_FALSE(out[str{"absent"}].valid());
        CHECK(hglrt::fn_all_valid(out));
        hglrt::KeyedEvaluation<decltype(out)> staged{out};
        staged.run([](auto& staged_out) {
            CHECK(hglrt::fn_all_valid(staged_out));
            // FN-15, TIME-7: a call is lent the evaluation, which holds the writes.
            const hglrt::Invalidation invalidated;
            CHECK(invalidated.lend(staged_out, [&] { return hglrt::fn_valid(staged_out); }));
        });
        ++evaluations;
    }
};

TEST_CASE("KeyedEvaluation skips invalid optional children in all_valid (TIME-9)") {
    CHECK(ran<OptionalBookWriter::Schema, OptionalBookWriter>(Dense<i64>{0, 1}) == Ran{2, 1});
}

using NestedSetBook = hglrt::dict<i64, hglrt::dict<i64, Members>>;
using NestedSetBookDelta = hglrt::dict_delta<i64, hglrt::dict<i64, Members>>;
using NestedSetBookSchema = hgraph::TSD<i64, hgraph::TSD<i64, MembersSchema>>;

/// Records each wake that a keyed result of the schema `S` gives its reader.
template <class S>
struct KeyedWatcher {
    static constexpr auto name = "test::keyed_watcher";
    using Record = Seen<typename hglrt::keyed_form<S>::type, typename hglrt::endpoint_read<S>::delta_type>;
    static inline std::vector<Record> seen;

    static void eval(hgraph::In<"book", S, hgraph::InputValidity::Unchecked> book, hgraph::DateTime now) {
        seen.push_back(seen_of(now, book));
    }
};

/// What a reader of `Writer`'s result, of the schema `S`, sees over `steps`.
template <class S, class Writer>
auto watched(const Dense<i64>& steps) {
    KeyedWatcher<S>::seen.clear();
    (void)hglrt::testing::run([&steps](hgraph::Wiring& wiring, datetime) {
        hgraph::wire<KeyedWatcher<S>>(wiring, hgraph::wire<Writer>(wiring, replayed(wiring, steps)));
    });
    return KeyedWatcher<S>::seen;
}

struct NestedRestoreWriter {
    static constexpr auto name = "test::nested_restore_writer";

    static void eval(hgraph::In<"step", hgraph::TS<i64>> step, hgraph::Out<NestedSetBookSchema> out) {
        if (step.value() == 0) {
            hglrt::publish(out, NestedSetBook{{5, {{10, {1, 2}}, {20, {3}}}}});
            return;
        }
        hglrt::KeyedEvaluation<decltype(out)> staged{out};
        staged.run([&](auto& out_) {
            // Remove outer key 5, then restore only inner key 10 with {9}.
            hglrt::publish(out_, NestedSetBookDelta{{}, {5}});
            hglrt::publish(
                out_, NestedSetBookDelta{{{5, hglrt::dict_delta<i64, Members>{{{10, MembersDelta{{9}, {}}}}, {}}}},
                                         {}});
        });
    }
};

TEST_CASE("KeyedEvaluation resets nested keyed descendants when restoring a removed key (TIME-7)") {
    const auto seen = watched<NestedSetBookSchema, NestedRestoreWriter>(Dense<i64>{0, 1});
    const auto expected_delta = NestedSetBookDelta{
        {{5, hglrt::dict_delta<i64, Members>{{{10, MembersDelta{{9}, {1, 2}}}}, {20}}}}, {}};
    CHECK(seen ==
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
            hglrt::publish(out, NestedSetBook{{1, {{10, {100}}}}});
        } else if (step.value() == 1) {
            hglrt::publish(out, NestedSetBook{{1, {{10, {100}}}}});
        } else if (step.value() == 2) {
            hglrt::publish(out, NestedSetBook{{1, {{10, {100}}}}, {2, {{20, {200}}}}});
        } else if (step.value() == 3) {
            // Removal-only delta on an unset nested dictionary establishes a valid empty inner dictionary.
            hglrt::publish(
                out, NestedSetBookDelta{{{3, hglrt::dict_delta<i64, Members>{{}, {99}}}}, {}});
        }
    }
};

TEST_CASE("Direct nested whole writes stay silent on unchanged entries and unset inner removals validate empty "
          "(TIME-7, TYPE-16)") {
    const auto seen = watched<NestedSetBookSchema, DirectNestedWholeWriter>(Dense<i64>{0, 1, 2, 3});
    CHECK(seen ==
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
                hglrt::publish(out_, NestedSetBook{{1, {{10, {100}}}}, {2, {{20, {200}}}}});
            } else if (step.value() == 1) {
                // Publish then invalidate leaves the output invalid (END-4).
                hglrt::publish(
                    out_, NestedSetBookDelta{{{1, hglrt::dict_delta<i64, Members>{{{10, MembersDelta{{101}, {}}}}, {}}}},
                                             {}});
                hglrt::fn_invalidate(out_);
                CHECK_FALSE(hglrt::fn_valid(out_));
                CHECK_FALSE(hglrt::fn_all_valid(out_));
                // hgraph is told once, when the handlers have ended (END-5).
                hglrt::fn_invalidate(out_);
                CHECK(hglrt::fn_valid(out));
                CHECK_FALSE(hglrt::fn_modified(out));
            } else if (step.value() == 2) {
                hglrt::publish(out_, NestedSetBook{{1, {{10, {100}}}}, {2, {{20, {200}}}}});
            } else if (step.value() == 3) {
                // No write follows an invalidate in one evaluation: a delta that names no
                // change would make the dictionary valid and empty (TIME-7).
                hglrt::fn_invalidate(out_);
                const auto code = [](auto&& write) -> std::optional<hgraph::Str> {
                    try {
                        write();
                    } catch (const hglrt::Failure& failure) {
                        return failure.error().code;
                    }
                    return std::nullopt;
                };
                CHECK(code([&] { hglrt::publish(out_, NestedSetBook{}); }) ==
                      hglrt::codes::write_after_invalidate);
                CHECK(code([&] { hglrt::publish(out_, NestedSetBookDelta{}); }) ==
                      hglrt::codes::write_after_invalidate);
                CHECK(code([&] { hglrt::publish(out_, NestedSetBookDelta{{}, {1}}); }) ==
                      hglrt::codes::write_after_invalidate);
                CHECK_FALSE(hglrt::fn_valid(out_));
                CHECK(hglrt::fn_valid(out));
            }
        });
        CHECK(hglrt::fn_valid(out) == (step.value() == 0 || step.value() == 2));
    }
};

TEST_CASE("KeyedEvaluation drops what invalidate(out) follows and fails a write after it (TIME-7, END-4)") {
    const auto seen = watched<NestedSetBookSchema, StagedInvalidationWriter>(Dense<i64>{0, 1, 2, 3});
    const auto seeded = NestedSetBook{{1, {{10, {100}}}}, {2, {{20, {200}}}}};
    const auto seeded_delta = NestedSetBookDelta{
        {{1, hglrt::dict_delta<i64, Members>{{{10, MembersDelta{{100}, {}}}}, {}}},
         {2, hglrt::dict_delta<i64, Members>{{{20, MembersDelta{{200}, {}}}}, {}}}},
        {}};
    CHECK(seen ==
          std::vector<Seen<NestedSetBook, NestedSetBookDelta>>{
              {start, true, true, seeded, seeded_delta},
              {start + 1us, false, false, std::nullopt, std::nullopt},
              {start + 2us, true, true, seeded, seeded_delta},
              {start + 3us, false, false, std::nullopt, std::nullopt},
          });
}

// ---- What an evaluation reads of its own writes, and gives hgraph (TIME-7) ---

using IntBook = hglrt::dict<i64, i64>;
using IntBookDelta = hglrt::dict_delta<i64, i64>;
using IntBookSchema = hgraph::TSD<i64, hgraph::TS<i64>>;

struct ReadBookWriter {
    static constexpr auto name = "test::read_book_writer";

    static void eval(hgraph::In<"step", hgraph::TS<i64>> step, hgraph::Out<IntBookSchema> out) {
        hglrt::KeyedEvaluation<decltype(out)>{out}.run([&](auto& out_) {
            if (step.value() == 0) {
                CHECK(hglrt_test::code_raised([&] { static_cast<void>(hglrt::checked_whole(out_)); }) ==
                      hglrt::codes::unset_read);
                hglrt::publish(out_, IntBook{{1, 10}, {2, 20}});
                CHECK(hglrt::checked_whole(out_) == IntBook{{1, 10}, {2, 20}});
            } else if (step.value() == 1) {
                CHECK(hglrt::checked_whole(out_) == IntBook{{1, 10}, {2, 20}});
                hglrt::publish(out_, IntBookDelta{{{8, 1}}, {}});
                CHECK(hglrt::checked_whole(out_) == IntBook{{1, 10}, {2, 20}, {8, 1}});
                hglrt::publish(out_, IntBookDelta{{}, {8}});
                CHECK(hglrt::checked_whole(out_) == IntBook{{1, 10}, {2, 20}});
            } else if (step.value() == 2) {
                hglrt::publish(out_, IntBookDelta{{}, {1}});
                CHECK(hglrt::checked_whole(out_) == IntBook{{2, 20}});
                auto place = hglrt::out_entry(out_, 1);
                CHECK(hglrt::checked_whole(out_) == IntBook{{2, 20}});
                hglrt::publish(place, i64{11});
                CHECK(hglrt::checked_whole(out_) == IntBook{{1, 11}, {2, 20}});
            } else {
                hglrt::publish(out_, IntBook{{3, 30}});
                hglrt::fn_invalidate(out_);
                CHECK(hglrt_test::code_raised([&] { static_cast<void>(hglrt::checked_whole(out_)); }) ==
                      hglrt::codes::unset_read);
                CHECK(hglrt_test::code_raised([&] { hglrt::publish(hglrt::out_entry(out_, 3), i64{1}); }) ==
                      hglrt::codes::write_after_invalidate);
            }
            // hgraph is given the change once, when the handlers have ended: until
            // then the output is as it was, its validity too.
            CHECK_FALSE(hglrt::fn_modified(out));
            CHECK(hglrt::fn_valid(out) == (step.value() != 0));
        });
        CHECK(hglrt::fn_modified(out) == (step.value() == 0 || step.value() == 2));
    }
};

TEST_CASE("an evaluation reads its own writes, and hgraph is given their net change once (TIME-7, END-5)") {
    const auto seen = watched<IntBookSchema, ReadBookWriter>(Dense<i64>{0, 1, 2, 3});
    CHECK(seen ==
          std::vector<Seen<IntBook, IntBookDelta>>{
              {start, true, true, IntBook{{1, 10}, {2, 20}}, IntBookDelta{{{1, 10}, {2, 20}}, {}}},
              {start + 2us, true, true, IntBook{{1, 11}, {2, 20}}, IntBookDelta{{{1, 11}}, {}}},
              {start + 3us, false, false, std::nullopt, std::nullopt},
          });
}

struct ReadMembersWriter {
    static constexpr auto name = "test::read_members_writer";
    static inline int evaluations = 0;

    static void eval(hgraph::In<"step", hgraph::TS<i64>> step, hgraph::Out<MembersSchema> out) {
        if (step.value() == 0) {
            hglrt::publish(out, Members{1, 2});
            // A node with one write reads the output itself.
            CHECK(hglrt::checked_whole(out) == Members{1, 2});
            ++evaluations;
            return;
        }
        hglrt::KeyedEvaluation<decltype(out)>{out}.run([&](auto& out_) {
            hglrt::publish(out_, MembersDelta{{8}, {1}});
            CHECK(hglrt::checked_whole(out_) == Members{2, 8});
            hglrt::publish(out_, Members{1, 2});
            CHECK(hglrt::checked_whole(out_) == Members{1, 2});
        });
        CHECK_FALSE(hglrt::fn_modified(out));
        ++evaluations;
    }
};

TEST_CASE("an evaluation reads its own writes to a set (TIME-1, TIME-7)") {
    CHECK(ran<MembersSchema, ReadMembersWriter>(Dense<i64>{0, 1}) == Ran{2, 1});
}

struct NestedPlaceWriter {
    static constexpr auto name = "test::nested_place_writer";

    static void eval(hgraph::In<"step", hgraph::TS<i64>> step, hgraph::Out<NestedSetBookSchema> out) {
        hglrt::KeyedEvaluation<decltype(out)>{out}.run([&](auto& out_) {
            if (step.value() == 0) {
                hglrt::publish(hglrt::out_entry(hglrt::out_entry(out_, 5), 10), Members{1, 2});
                hglrt::publish(hglrt::out_entry(hglrt::out_entry(out_, 5), 10), MembersDelta{{3}, {1}});
                CHECK(hglrt::checked_whole(out_) == NestedSetBook{{5, {{10, {2, 3}}}}});
            } else {
                // A value given whole replaces what the entry holds, and here
                // gives it back what it held.
                hglrt::publish(hglrt::out_entry(hglrt::out_entry(out_, 5), 10), Members{7});
                CHECK(hglrt::checked_whole(out_) == NestedSetBook{{5, {{10, {7}}}}});
                hglrt::publish(hglrt::out_entry(hglrt::out_entry(out_, 5), 10), Members{2, 3});
            }
        });
        CHECK(hglrt::fn_modified(out) == (step.value() == 0));
    }
};

TEST_CASE("an evaluation holds the writes of its entries (TIME-7, GEN-20)") {
    const auto seen = watched<NestedSetBookSchema, NestedPlaceWriter>(Dense<i64>{0, 1});
    CHECK(seen ==
          std::vector<Seen<NestedSetBook, NestedSetBookDelta>>{
              {start, true, true, NestedSetBook{{5, {{10, {2, 3}}}}},
               NestedSetBookDelta{{{5, hglrt::dict_delta<i64, Members>{{{10, MembersDelta{{2, 3}, {}}}}, {}}}}, {}}},
          });
}

struct FailingBookWriter {
    static constexpr auto name = "test::failing_book_writer";
    static inline int evaluations = 0;

    static void eval(hgraph::In<"step", hgraph::TS<i64>> step, hgraph::Out<IntBookSchema> out) {
        const auto code = hglrt_test::code_raised([&] {
            hglrt::KeyedEvaluation<decltype(out)>{out}.run([&](auto& out_) {
                hglrt::publish(out_, IntBookDelta{{{8, 1}}, {}});
                hglrt::publish(out_, IntBookDelta{{}, {8}});
                hglrt::publish(out_, IntBookDelta{{{1, step.value()}}, {}});
                hglrt::fail(hglrt::codes::unset_read, "the handler fails here", std::source_location::current());
            });
        });
        CHECK(code == hglrt::codes::unset_read);
        CHECK(hglrt::checked_whole(out) == IntBook{{1, step.value()}});
        CHECK(hglrt::fn_delta_value(out) == IntBookDelta{{{1, step.value()}}, {}});
        ++evaluations;
    }
};

TEST_CASE("the net of the writes before a failure is published with it (ERR-8, TIME-7)") {
    CHECK(ran<IntBookSchema, FailingBookWriter>(Dense<i64>{4}) == Ran{1, 1});
}

struct FailingClearWriter {
    static constexpr auto name = "test::failing_clear_writer";

    static void eval(hgraph::In<"step", hgraph::TS<i64>> step, hgraph::Out<IntBookSchema> out) {
        if (step.value() == 0) {
            hglrt::publish(out, IntBook{{1, 10}});
            return;
        }
        const auto code = hglrt_test::code_raised([&] {
            hglrt::KeyedEvaluation<decltype(out)>{out}.run([&](auto& out_) {
                hglrt::publish(out_, IntBookDelta{{{8, 1}}, {}});
                hglrt::fn_invalidate(out_);
                CHECK(hglrt::fn_valid(out));
                hglrt::fail(hglrt::codes::unset_read, "the handler fails here", std::source_location::current());
            });
        });
        CHECK(code == hglrt::codes::unset_read);
        CHECK_FALSE(hglrt::fn_valid(out));
    }
};

TEST_CASE("an invalidation before a failure is made with it (ERR-8, END-4, TIME-7)") {
    CHECK(watched<IntBookSchema, FailingClearWriter>(Dense<i64>{0, 1}) ==
          std::vector<Seen<IntBook, IntBookDelta>>{
              {start, true, true, IntBook{{1, 10}}, IntBookDelta{{{1, 10}}, {}}},
              {start + 1us, false, false, std::nullopt, std::nullopt},
          });
}

/// The code of the failure of a checked read of `out[key]`, or none.
template <class E>
std::optional<std::string> entry_read_code(const E& out, i64 key) {
    return hglrt_test::code_raised([&] { static_cast<void>(hglrt::checked_whole(hglrt::keyed_child(out, key))); });
}

struct ReadEntriesWriter {
    static constexpr auto name = "test::read_entries_writer";
    static inline int evaluations = 0;

    static void eval(hgraph::In<"step", hgraph::TS<i64>> step, hgraph::Out<IntBookSchema> out) {
        const auto read = [](const auto& book, i64 key) {
            return hglrt::checked_whole(hglrt::keyed_child(book, key));
        };
        if (step.value() == 0) {
            CHECK(entry_read_code(out, 1) == hglrt::codes::unset_read);
            hglrt::publish(out, IntBook{{1, 10}, {2, 20}});
            // A node with one write reads the output itself, and adds no key.
            CHECK(read(out, 1) == 10);
            CHECK(entry_read_code(out, 7) == hglrt::codes::unset_read);
            CHECK(hglrt::checked_whole(out) == IntBook{{1, 10}, {2, 20}});
            ++evaluations;
            return;
        }
        hglrt::KeyedEvaluation<decltype(out)>{out}.run([&](auto& out_) {
            CHECK(read(out_, 2) == 20);
            CHECK(entry_read_code(out_, 8) == hglrt::codes::unset_read);
            hglrt::publish(hglrt::out_entry(out_, 8), i64{80});
            CHECK(read(out_, 8) == 80);
            CHECK(entry_read_code(out, 8) == hglrt::codes::unset_read);
            // Removed, and restored.
            hglrt::publish(out_, IntBookDelta{{}, {1, 8}});
            CHECK(entry_read_code(out_, 1) == hglrt::codes::unset_read);
            CHECK(entry_read_code(out_, 8) == hglrt::codes::unset_read);
            hglrt::publish(hglrt::out_entry(out_, 1), i64{11});
            CHECK(read(out_, 1) == 11);
            CHECK(hglrt::checked_whole<hglrt::read_as::result>(hglrt::keyed_child(out_, 1)).has_value());
            CHECK_FALSE(hglrt::checked_whole<hglrt::read_as::result>(hglrt::keyed_child(out_, 8)).has_value());
            hglrt::publish(out_, IntBook{{3, 30}});
            CHECK(read(out_, 3) == 30);
            CHECK(entry_read_code(out_, 2) == hglrt::codes::unset_read);
            hglrt::fn_invalidate(out_);
            CHECK(entry_read_code(out_, 3) == hglrt::codes::unset_read);
        });
        ++evaluations;
    }
};

struct ReadNestedEntriesWriter {
    static constexpr auto name = "test::read_nested_entries_writer";
    static inline int evaluations = 0;

    static void eval(hgraph::In<"step", hgraph::TS<i64>> step, hgraph::Out<NestedSetBookSchema> out) {
        if (step.value() == 0) {
            hglrt::publish(out, NestedSetBook{{5, {{10, {1, 2}}, {20, {3}}}}});
            CHECK(hglrt::checked_whole(hglrt::keyed_child(hglrt::keyed_child(out, 5), 10)) == Members{1, 2});
            ++evaluations;
            return;
        }
        hglrt::KeyedEvaluation<decltype(out)>{out}.run([&](auto& out_) {
            const auto inner = [&](i64 key) { return hglrt::keyed_child(hglrt::keyed_child(out_, 5), key); };
            CHECK(hglrt::checked_whole(inner(10)) == Members{1, 2});
            hglrt::publish(hglrt::out_entry(hglrt::out_entry(out_, 5), 10), MembersDelta{{4}, {1}});
            CHECK(hglrt::checked_whole(inner(10)) == Members{2, 4});
            CHECK(hglrt::checked_whole(inner(20)) == Members{3});
            CHECK_FALSE(hglrt::fn_valid(inner(30)));
            // The outer key removed and restored keeps nothing of what it held.
            hglrt::publish(out_, NestedSetBookDelta{{}, {5}});
            CHECK_FALSE(hglrt::fn_valid(inner(10)));
            hglrt::publish(hglrt::out_entry(hglrt::out_entry(out_, 5), 20), Members{9});
            CHECK_FALSE(hglrt::fn_valid(inner(10)));
            CHECK(hglrt::checked_whole(inner(20)) == Members{9});
            CHECK(hglrt::checked_whole(hglrt::keyed_child(out_, 5)) == NestedSetBook::mapped_type{{20, {9}}});
        });
        ++evaluations;
    }
};

TEST_CASE("an evaluation reads the entries that its writes have made (TIME-1, TIME-7)") {
    CHECK(ran<IntBookSchema, ReadEntriesWriter>(Dense<i64>{0, 1}) == Ran{2, 2});
    CHECK(ran<NestedSetBookSchema, ReadNestedEntriesWriter>(Dense<i64>{0, 1}) == Ran{2, 2});
}

// hgl-compiler#856: a loop that writes one key does not grow what is held.
TEST_CASE("an evaluation holds the keys written, not each write (TIME-7)") {
    const hgraph::TSDataView unset{};
    hglrt::keyed_detail::KeyedWrites<IntBookSchema> book;
    hglrt::keyed_detail::KeyedWrites<MembersSchema> members;
    for (i64 i = 0; i < 1000; ++i) {
        book.record(unset, IntBookDelta{{{i % 2, i}}, {}});
        book.record(unset, IntBookDelta{{}, {0}});
        members.record(unset, MembersDelta{{i % 2}, {}});
    }
    CHECK(book.entries.size() == 2);
    CHECK(book.delta() == IntBookDelta{{{1, 999}}, {}});
    CHECK(members.members.size() == 2);
}

} // namespace
