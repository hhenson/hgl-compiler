// What the generated code of a node with a scheduler or an alarm, and of a
// source with declarations or hooks, needs beside capabilities.h and
// sources.h: whether an input ticked in a node's evaluation, which tells a
// wake by the node's inputs from one by its timer (the language's TIME-3 and
// TIME-9), and a capability lent to a source's body for one resumption
// (SOURCE-1, TIME-8).
#pragma once

// The node keeps what its source's body reaches in a `std::unique_ptr`,
// where it does not move.
#include <hglrt/endpoints.h>
#include <hglrt/failure.h>

#include <cstdint>
#include <memory>
#include <optional>
#include <stdexcept>
#include <utility>
#include <vector>

namespace hglrt {

// ---- What woke a node (TIME-3, TIME-9) --------------------------------------

namespace detail {

/// TIME-3, END-2: use the same publication test as an explicit `modified`
/// for composites. Other inputs report publications directly.
template <class E>
bool published(const E& input) {
    if constexpr (requires { endpoint_read<schema_of<E>>::valid(input); } ||
                  requires { requires can_resize<schema_of<E>>; }) {
        return fn_modified(input);
    } else {
        return input.modified();
    }
}

} // namespace detail

/// TIME-3, TIME-11, END-4: an active input wakes the node on a
/// publication or a transition to invalid. The caller checks activity
/// separately since passive inputs can also report either event. hgraph's
/// `invalidated` sees a scalar cleared in place alone, by the producer and
/// not as the input saw it; `LossWatch` sees every loss of the input, and a
/// struct's, a tuple's or a list's is seen by it alone.
template <class E>
bool ticked(const E& input) {
    return detail::published(input) || input.invalidated();
}

/// Whether an input that is not valid lost its value in the present cycle,
/// read from the data it is bound to and from the binding it had before one
/// that moved: a value cleared, a list's last value cut off, a key gone. So
/// it is right after a cycle in which another node's failure ended the pass
/// before the input's node (ERR-8). Returns nothing where the data cannot
/// establish a loss, including when a departing target publishes in the
/// switch cycle (TIME-10). A list that had no positions and was given some
/// needs the producer's record of whether it held an empty value. `empty`
/// supplies the fallback.
[[nodiscard]] std::optional<bool> lost_in_cycle(const hgraph::TSInputView& input, bool empty);

namespace detail {

/// TIME-3, TIME-10: hgraph follows a struct, a tuple or a fixed list through a
/// reference by a link for each part. When the reference comes to designate
/// nothing it unbinds each link and tells the readers of that part, but not
/// those of the whole. This makes the reader of the whole `input` observe each
/// part too, or no longer. Does nothing for another input.
void watch_parts(const hgraph::TSInputView& input, bool watch);

/// Whether a part of such an `input` has no source now.
[[nodiscard]] bool has_unbound_part(const hgraph::TSInputView& input);

/// CTRL-13, TIME-3: whether this result sampled a branch in the current
/// cycle, including an empty branch whose binding left no move record.
[[nodiscard]] bool selected_this_cycle(const hgraph::TSOutputView& source);

} // namespace detail

/// What a node's state keeps of an input from one evaluation to the next,
/// for `LossWatch`.
struct InputRecord {
    /// Whether it was valid while active as the evaluation ended.
    bool valid{false};
    /// Whether it was active then.
    bool active{false};
    /// The failure count for detecting skipped evaluations.
    std::uint64_t failures{failures_interrupting_evaluation()};
};

/// The state of a lifted call's node that asks what woke it (FN-11, TIME-3).
struct InputRecords {
    /// The cycle the node started in (CTRL-2).
    hgraph::DateTime started{};
    /// One for each input that the call runs without.
    std::vector<InputRecord> of{};
};

/// Whether an active input lost its value in this evaluation (TIME-3,
/// END-4), whatever its type and however it lost it: a collection whose last
/// child went, an entry whose key went or that the key no longer selects, a
/// designation withdrawn. hgraph wakes the node for each with `modified` and
/// `invalidated` false. `lost_in_cycle` answers. Where it cannot, `record`
/// does: the input lost what it held as the last evaluation ended. After a
/// failure the node may have missed a cycle, and the value that came in it:
/// hgraph's wake is then taken for a loss.
///
/// A node that starts in this cycle, at `started`, never had what a producer
/// loses in it, and its input lost nothing (CTRL-2).
///
/// It is made as `eval` is entered, before anything that can fail, and
/// writes `record` as `eval` ends, by a failure too (ERR-8): a loss is one
/// wake. A passive input holds nothing, and one made active in the
/// evaluation holds the validity it has there, not that of before its pause.
template <class E>
class [[nodiscard]] LossWatch {
  public:
    LossWatch(const E& input, InputRecord& record, hgraph::DateTime started)
        : input_(input), record_(record), moved_(moves(input, record, started)),
          lost_(moved_ && !fn_valid(input) && loses(input, record, started)) {}
    ~LossWatch() {
        const bool active = fn_is_active(input_);
        const bool valid = active && (moved_ ? fn_valid(input_) : record_.valid);
        // Only an input that holds a value can lose one. hgraph keeps the
        // parts observed while the input follows the same reference.
        if (valid && (!record_.valid || input_.base().delta_is_sampled_rebind())) {
            detail::watch_parts(input_.base(), true);
        } else if (!active && record_.active) {
            detail::watch_parts(input_.base(), false);
        }
        record_ = {.valid = valid,
                   .active = active,
                   .failures = failures_interrupting_evaluation()};
    }

    LossWatch(const LossWatch&) = delete;
    LossWatch& operator=(const LossWatch&) = delete;
    LossWatch(LossWatch&&) = delete;
    LossWatch& operator=(LossWatch&&) = delete;

    /// Whether the input was valid and is not.
    [[nodiscard]] bool lost() const noexcept { return lost_; }

  private:
    /// False where the input is as valid as `record` says: it was active then,
    /// no cycle was missed since, and this one moved no value of it. Only a form
    /// whose validity can take a walk of its entries is asked.
    static bool moves(const E& input, const InputRecord& record, hgraph::DateTime started) {
        if constexpr (requires { requires detail::sized_entries<schema_of<E>>; }) {
            const auto& view = input.base();
            return !record.active || record.failures != failures_interrupting_evaluation() ||
                   started == view.evaluation_time() || detail::value_moved(view);
        } else {
            return true;
        }
    }

    static bool loses(const E& input, const InputRecord& record, hgraph::DateTime started) {
        const auto& view = input.base();
        if (started == view.evaluation_time()) {
            return false;
        }
        const bool failed = record.failures != failures_interrupting_evaluation();
        // TIME-10: hgraph leaves no record of a reference that came to
        // designate nothing in the parts it unbinds. The reader held a value
        // as its last evaluation ended and has missed no cycle since, so it
        // lost it now. After a failure the record cannot tell when.
        if (!failed && record.valid && detail::has_unbound_part(view)) {
            return true;
        }
        // CTRL-13, TIME-3: a forwarding result can lose its producer as
        // the branch starts. After a failure, require evidence of a
        // selection in this cycle as well as the reader's old value.
        if (record.active && record.valid) {
            const auto source = view.bound_output();
            if (source.bound() && source.forwarding() && (!failed || detail::selected_this_cycle(source))) {
                return true;
            }
        }
        // Use the reader's previous observation when producer evidence is
        // unavailable. After a failure that observation may be stale.
        const bool empty = failed ? view.modified() : record.valid;
        return lost_in_cycle(view, empty).value_or(record.valid || failed);
    }

    const E& input_;
    InputRecord& record_;
    bool moved_;
    bool lost_;
};

/// `ticked` of an input whose losses `watch` sees. hgraph's `invalidated` is
/// the producer's, so it is not asked.
template <class E>
bool ticked(const E& input, const LossWatch<E>& watch) {
    return detail::published(input) || watch.lost();
}

// ---- What a source's body reaches (SOURCE-1, TIME-8) ------------------------

template <class T>
class Lending;

/// A capability of type `T` (`Clock`, `Logger`, `GlobalState`) that a
/// source's body reads where it injects one (SOURCE-1: a source "injects
/// `clock`, `logger`, and `global_state`"). The body is a coroutine that
/// lives from one evaluation of its node to the next, and a capability "is
/// not retained" (TIME-8): its node lends it one for each resumption, made
/// from the view of that evaluation, with a `Lending`, and takes it back
/// after. The body holds a reference to this, which the node keeps where it
/// does not move.
template <class T>
class Lent {
  public:
    /// The capability lent for this resumption. The body runs only while
    /// its node lends it, so one not lent is a fault of the generated code,
    /// and no HGL failure (ERR-1).
    [[nodiscard]] const T& get() const {
        if (!held_.has_value()) {
            throw std::logic_error("hglrt: a source's body read a capability not lent to it");
        }
        return *held_;
    }

  private:
    friend class Lending<T>;
    std::optional<T> held_{};
};

/// Lends `value` to the body through `slot` for as long as this lives, one
/// resumption of the body: it is taken back when this ends, the resumption
/// failing included.
template <class T>
class [[nodiscard]] Lending {
  public:
    Lending(Lent<T>& slot, T value) : slot_(slot) { slot_.held_.emplace(std::move(value)); }
    ~Lending() { slot_.held_.reset(); }

    Lending(const Lending&) = delete;
    Lending& operator=(const Lending&) = delete;
    Lending(Lending&&) = delete;
    Lending& operator=(Lending&&) = delete;

  private:
    Lent<T>& slot_;
};

} // namespace hglrt

template <>
struct hgraph::scalar_descriptor<hglrt::InputRecords> {
    [[nodiscard]] static constexpr bool is_concrete() noexcept { return true; }
    [[nodiscard]] static const ValueTypeMetaData* value_meta() {
        return TypeRegistry::instance().register_scalar<hglrt::InputRecords>("hglrt.input_records");
    }
};
