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
#include <string>
#include <string_view>
#include <type_traits>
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

/// Whether every part of a V has a text (`can_text`), as far as its type says:
/// what an `any` or an abstract struct holds is known as the program runs.
template <class V>
struct says_text : hglrt::detail::can_text<V> {};
/// An atomic struct's trace has no HGL name, and the text of the struct.
template <class S>
struct says_text<atomic_trace<S>> : says_text<S> {};

/// Whether a T is what the trace of an `atomic<V>` that is not nullable is of:
/// its delta D is the V itself (TYPE-16: "`atomic<V>`: V"), and only the
/// wrapper that says so in C++ is another type than it.
template <class T, class D>
inline constexpr bool whole_atomic = std::is_same_v<T, atomic_trace<D>>;

/// Whether a T and its delta D have a text at every depth, so that what
/// `published_text` writes of a publication says all of it.
template <class T, class D>
inline constexpr bool has_text =
    says_text<D>::value && (publishes_whole<T> || whole_atomic<T, D> || says_text<T>::value);

/// The text of the publication `seen`: that of a failed comparison
/// (`seen_text`), but for an atomic's, which is its value once.
template <class T, class D>
std::string published_text(const Seen<T, D>& seen) {
    if constexpr (whole_atomic<T, D>) {
        return text_of(*seen.published);
    } else {
        return seen_text(seen);
    }
}

/// Writes each publication of `trace` (`published_text`), which is exact and
/// in a fixed order: an `f64` as the shortest digits that read back as it,
/// with the sign of a zero, and a set and a dictionary in the order of their
/// members' text. A result type with no text gives one cell, `?`, where it
/// first published; a publication that holds a value with none in an `any` or
/// an abstract struct is `?`, and those after it are written.
template <class T, class D>
void record_cells(RunRecord& record, const Recording<T, D>& trace) {
    if (!record.on()) {
        return;
    }
    for (const Seen<T, D>& seen : relative(trace, trace.start)) {
        const duration after = std::get<duration>(seen.key);
        if constexpr (has_text<T, D>) {
            (void)hglrt::detail::text_was_missing();
            const std::string text = published_text(seen);
            record.cell(after, hglrt::detail::text_was_missing() ? "?" : text);
        } else {
            record.cell(after, "?");
            return;
        }
    }
}

} // namespace hglrt::testing::detail
