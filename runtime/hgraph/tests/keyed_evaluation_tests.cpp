// Unit tests of what one evaluation makes of several writes to a set or a dictionary
// (keyed.h, `KeyedEvaluation`): the change it stages, and what a reader sees of the
// change it publishes, nested entries and `invalidate(out)` among them, in simulation.
#include "keyed_seen.h"

#include <optional>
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
static_assert(!hglrt::keyed_detail::needs_ordered_writes<AbstractRows>::value);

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
            hglrt::keyed_publish(out, initial);
            static_cast<void>(out[str{"bad"}]);
            return;
        }
        hglrt::KeyedEvaluation<decltype(out)> staged{out};
        StagedBookStep seen;
        staged.run([&](auto& out_) {
            seen.before_all_valid = hglrt::fn_all_valid(out_);
            if (step.value() == 1) {
                // Touching another key leaves the pre-existing invalid slot unresolved.
                hglrt::keyed_publish(out_, BookDelta{{{"tmp", 1}}, {}});
                seen.mid_all_valid = hglrt::fn_all_valid(out_);
                hglrt::keyed_publish(out_, BookDelta{{}, {"tmp"}});
                seen.after_all_valid = hglrt::fn_all_valid(out_);
            } else if (step.value() == 2) {
                // Removing the invalid slot flips all_valid to true while committing only that key.
                hglrt::keyed_publish(out_, BookDelta{{}, {"bad"}});
                seen.mid_all_valid = hglrt::fn_all_valid(out_);
                seen.after_all_valid = hglrt::fn_all_valid(out_);
            } else if (step.value() == 3) {
                // Sparse churn on an all-valid dictionary stays silent downstream.
                hglrt::keyed_publish(out_, BookDelta{{{"tmp", 9}}, {}});
                seen.mid_all_valid = hglrt::fn_all_valid(out_);
                hglrt::keyed_publish(out_, BookDelta{{}, {"tmp"}});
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

struct OptionalBookWriter {
    static constexpr auto name = "test::optional_book_writer";
    using Schema = hgraph::TSD<str, hgraph::TS<hgraph::Optional<i64>>>;

    static void eval(hgraph::In<"step", hgraph::TS<i64>> step, hgraph::Out<Schema> out) {
        if (step.value() == 0) {
            hglrt::keyed_publish(out, hglrt::dict<str, std::optional<i64>>{{"present", 3}});
            static_cast<void>(out[str{"absent"}]);
            return;
        }
        CHECK_FALSE(out[str{"absent"}].valid());
        CHECK(hglrt::fn_all_valid(out));
        hglrt::KeyedEvaluation<decltype(out)> staged{out};
        staged.run([](auto& staged_out) { CHECK(hglrt::fn_all_valid(staged_out)); });
    }
};

TEST_CASE("KeyedEvaluation skips invalid optional children in all_valid (TIME-9)") {
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, datetime) {
        hgraph::wire<OptionalBookWriter>(wiring, replayed(wiring, Dense<i64>{0, 1}));
    });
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
                CHECK_FALSE(hglrt::fn_all_valid(out_));
            } else if (step.value() == 2) {
                hglrt::keyed_publish(out_, NestedSetBook{{1, {{10, {100}}}}, {2, {{20, {200}}}}});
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
                CHECK(code([&] { hglrt::keyed_publish(out_, NestedSetBook{}); }) ==
                      hglrt::codes::write_after_invalidate);
                CHECK(code([&] { hglrt::keyed_publish(out_, NestedSetBookDelta{}); }) ==
                      hglrt::codes::write_after_invalidate);
                CHECK(code([&] { hglrt::keyed_publish(out_, NestedSetBookDelta{{}, {1}}); }) ==
                      hglrt::codes::write_after_invalidate);
                CHECK_FALSE(hglrt::fn_valid(out_));
            }
        });
    }
};

TEST_CASE("KeyedEvaluation drops what invalidate(out) follows and fails a write after it (TIME-7, END-4)") {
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
    CHECK(nested_restore_seen ==
          std::vector<Seen<NestedSetBook, NestedSetBookDelta>>{
              {start, true, true, seeded, seeded_delta},
              {start + 1us, false, false, std::nullopt, std::nullopt},
              {start + 2us, true, true, seeded, seeded_delta},
              {start + 3us, false, false, std::nullopt, std::nullopt},
          });
}

} // namespace
