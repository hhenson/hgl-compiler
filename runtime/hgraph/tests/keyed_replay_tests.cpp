// Unit tests of the direct replay of deltas to a set and to a dictionary of scalars
// against `KeyedEvaluation` (keyed.h): the same writes to both, and what a reader and
// a relay of the delta see of each, in simulation.
#include "keyed_seen.h"

#include <vector>

using namespace hglrt_keyed_test;

namespace {

using hglrt::i64;
using hglrt::testing::Dense;

using Members = hglrt::set<i64>;
using MembersDelta = hglrt::set_delta<i64>;
using MembersSchema = hgraph::TSS<i64>;

using hglrt_test::start;

using hglrt_test::replayed;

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

} // namespace
