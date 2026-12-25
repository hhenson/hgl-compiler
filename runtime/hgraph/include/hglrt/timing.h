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

#include <memory>
#include <optional>
#include <stdexcept>
#include <utility>

namespace hglrt {

// ---- What woke a node (TIME-3, TIME-9) --------------------------------------

/// TIME-3, TIME-11, END-4: an active input wakes the node on a
/// publication or a transition to invalid. The caller checks activity
/// separately since passive inputs can also report either event. hgraph's
/// `invalidated` sees a scalar cleared in place alone; `LossWatch` sees
/// every other loss.
template <class E>
bool ticked(const E& input) {
    return input.modified() || input.invalidated();
}

/// Whether an active input lost its value since its node last evaluated
/// (TIME-3, END-4), whatever its type and however it lost it: a collection
/// whose last child went, an entry whose key went or that the key no longer
/// selects, a designation withdrawn. hgraph wakes the node for each with
/// `modified` and `invalidated` false, so the node's state keeps, in `held`,
/// whether the input was valid while active as the last evaluation ended.
///
/// It is made as `eval` is entered, before anything that can fail, and
/// writes `held` as `eval` ends, by a failure too (ERR-8): a loss is one
/// wake. A passive input holds nothing, and one made active in the
/// evaluation holds the validity it has there, not that of before its pause.
template <class E>
class [[nodiscard]] LossWatch {
  public:
    LossWatch(const E& input, bool& held)
        : input_(input), held_(held), lost_(held && !fn_valid(input)) {}
    ~LossWatch() { held_ = fn_is_active(input_) && fn_valid(input_); }

    LossWatch(const LossWatch&) = delete;
    LossWatch& operator=(const LossWatch&) = delete;
    LossWatch(LossWatch&&) = delete;
    LossWatch& operator=(LossWatch&&) = delete;

    /// Whether the input was valid and is not.
    [[nodiscard]] bool lost() const noexcept { return lost_; }

  private:
    const E& input_;
    bool& held_;
    bool lost_;
};

/// `ticked` of an input whose losses `watch` sees.
template <class E>
bool ticked(const E& input, const LossWatch<E>& watch) {
    return ticked(input) || watch.lost();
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
