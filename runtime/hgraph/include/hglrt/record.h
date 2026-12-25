// The record of what each run of a test published, by which two targets are
// compared cell by cell (docs/architecture/runner.md, "The record of a
// run"). The host writes it into its results file where it is asked to
// (host.h, `--record`), and `evaluate` and `run` (testing.h) say what goes in
// it; where it is not asked to, nothing here writes or reads a value.
#pragma once

#include <hglrt/any.h>
#include <hglrt/structs.h>
#include <hglrt/temporal.h>
#include <hglrt/traces.h>
#include <hglrt/values.h>

#include <cstdint>
#include <exception>
#include <string_view>
#include <variant>

namespace hglrt::testing::detail {

/// The lines of one run in the record: `eval`, a `cell` for each publication
/// of its result, and `ended` or `broke`. Each is written as it is given, so
/// that a run which stops the process leaves those before it.
class RunRecord {
  public:
    /// The record of a run that the running statement of the test makes: one
    /// that writes nothing where the host keeps no record, and where the run
    /// is not `simulated`, as the times of a run in real time are no two
    /// runs' alike.
    explicit RunRecord(bool simulated);
    RunRecord(const RunRecord&) = delete;
    RunRecord& operator=(const RunRecord&) = delete;

    /// Whether anything is written.
    [[nodiscard]] bool on() const noexcept { return on_; }

    /// The run's graph is built: writes `eval`. A run that another's entry
    /// makes as it is wired is so written whole before the other. What
    /// follows writes it first where this was not called.
    void begin();

    /// The result published `text`, `after` the run's start.
    void cell(duration after, std::string_view text);

    /// The run stopped normally.
    void ended();

    /// The run failed with `failure`: its execution code, or `-`.
    void broke(const std::exception_ptr& failure);

  private:
    std::uint_least32_t line_;
    bool on_;
    bool begun_ = false;
};

/// Whether every part of a V has a text (`can_text`).
template <class V>
struct says_text : hglrt::detail::can_text<V> {};
/// An atomic struct's trace has no HGL name, and the text of the struct.
template <class S>
struct says_text<atomic_trace<S>> : says_text<S> {};

/// Whether a T and its delta D have a text at every depth, so that what
/// `seen_text` writes of a publication says all of it.
template <class T, class D>
inline constexpr bool has_text = says_text<D>::value && (publishes_whole<T> || says_text<T>::value);

/// Writes each publication of `trace` as a failed comparison writes it
/// (`seen_text`), which is exact and in a fixed order: an `f64` as the
/// shortest digits that read back as it, with the sign of a zero, and a set
/// and a dictionary in the order of their members' text. A result type with
/// no text gives one cell, `?`, where it first published.
template <class T, class D>
void record_cells(RunRecord& record, const Recording<T, D>& trace) {
    if (!record.on()) {
        return;
    }
    for (const Seen<T, D>& seen : relative(trace, trace.start)) {
        const duration after = std::get<duration>(seen.key);
        if constexpr (has_text<T, D>) {
            record.cell(after, seen_text(seen));
        } else {
            record.cell(after, "?");
            return;
        }
    }
}

} // namespace hglrt::testing::detail
