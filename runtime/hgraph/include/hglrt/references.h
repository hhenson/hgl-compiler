// The `ref` mode of a node's parameters and result (the language's FN-16,
// TIME-10; core's END-10): what the generated code of a node calls to read
// a designation.
//
// A `ref` parameter of T is hgraph's `REF<S>` input, and a `ref` result
// hgraph's `REF<S>` output, S the temporal form of T: a reference is a
// temporal value whose payload designates an endpoint (TIME-10). A
// node's `REF` input given an ordinary connection holds a reference to it,
// and an ordinary input given a `REF` output observes what it designates,
// as hgraph binds them. What the generated code reads of a reference is
// what it designates, here, which it publishes to a `ref` result whole;
// it never reads the endpoint designated through it.
#pragma once

#include <hglrt/checked.h>
#include <hglrt/endpoints.h>
#include <hglrt/values.h>

#include <hgraph/types/generated.h>

#include <concepts>
#include <cstddef>
#include <exception>
#include <memory>
#include <source_location>
#include <utility>

namespace hglrt {

/// What the `REF` input `input` designates now: the reference it holds,
/// or the empty reference where it holds none. FN-16: "Returning a whole
/// `ref` parameter samples its current designation when the `return`
/// executes"; TIME-10: "`valid` of a `ref` parameter is whether a
/// reference is present", and one that holds none designates nothing. It
/// is also what a node publishes where its `ref` result designates an
/// ordinary input, read through the `REF` input it is given that input
/// again on.
template <class In>
    requires requires(const In& input) {
        { input.value() } -> std::same_as<::hgraph::TimeSeriesReference>;
    } ::hgraph::TimeSeriesReference
designation(const In& input) {
    return input.valid() ? input.value() : ::hgraph::TimeSeriesReference::empty();
}

/// FN-16, END-4, END-10: mirror a followed reference, including its
/// withdrawal. The node retains the selected path so that its next
/// binding reaches readers even if no handler runs (MAP-8, TIME-10).
template <class In, class Out>
void follow_designation(const In& input, const Out& out) {
    if (input.valid()) {
        out.set(input.value());
    } else if (out.valid()) {
        fn_invalidate(out);
    }
}

/// `index`, the position of a fixed list of `size` elements that a `ref`
/// result is made to designate, `return items[idx]` (FN-16: "Returning
/// ... a child path such as `items[idx]` designates that logical
/// endpoint"). Negative indices count from the end; an index outside the
/// list fails with `value.index_out_of_range` (EXPR-3, EXPR-7).
inline i64 designated_position(i64 index, std::size_t size,
                               std::source_location where = std::source_location::current()) {
    return static_cast<i64>(detail::list_position(index, size, where));
}

/// A forwarding child watched by a dictionary selector (TIME-10, IDX-6).
/// The input path survives rebinding even when the new dictionary has no
/// such slot. Keep its view for passivation only, never to read old data.
/// The node state is copyable while the SDK's input view is move-only.
struct EntryWatch {
    std::size_t slot{hgraph::TS_DATA_NO_CHILD_ID};
    std::shared_ptr<hgraph::TSInputView> child;

    void clear() {
        if (child) {
            child->make_passive();
            child.reset();
            slot = hgraph::TS_DATA_NO_CHILD_ID;
        }
    }
};

namespace detail {

/// Select a logical dictionary entry through a structural input. A
/// forwarding slot without a binding has to be observed until it binds.
/// A node's held key also follows later changes to a forwarding binding.
template <class Out>
void select_entry(hgraph::TSDInputView& entries, const hgraph::ValueView& wanted,
                  EntryWatch& watch, const Out& out, bool follow_rebinding = false) {
    // TIME-10, IDX-6: only a valid key watches for an entry to appear.
    // Both an invalid key and an absent entry release any pending child.
    std::size_t slot = hgraph::TS_DATA_NO_CHILD_ID;
    if (wanted.valid()) {
        entries.base().make_key_active(wanted);
        slot = entries.find_slot(wanted);
    }
    if (watch.slot != slot) {
        watch.clear();
    }
    if (!wanted.valid()) {
        entries.make_passive();
    }
    hgraph::TimeSeriesReference reference = hgraph::TimeSeriesReference::empty();
    if (slot != hgraph::TS_DATA_NO_CHILD_ID) {
        hgraph::TSInputView entry = entries.at_slot(slot);
        reference = entry.reference();
        const bool watch_binding = [&] {
            if (!follow_rebinding && !reference.is_empty()) {
                return false;
            }
            const auto position = entry.bound_output();
            return position.bound() && position.forwarding();
        }();
        if (watch_binding) {
            entry.make_active();
            if (!watch.child) {
                watch.child = std::make_shared<hgraph::TSInputView>(std::move(entry));
                watch.slot = slot;
            }
        } else {
            watch.clear();
        }
    }
    // TIME-10: hgraph suppresses repeats, but the first write over an
    // expired peer is a change even though that peer already reads empty.
    out.set(reference);
}

} // namespace detail

/// `dictionary[key]` in a graph, by a node of its own that `key` and the
/// dictionary's membership wake: its result `out` is made to designate the
/// entry `key` names (EXPR-7: "Temporal dictionary key selection may give
/// a reference, a designation of the keyed child (TIME-10)"), and an
/// ordinary reader of it observes that entry, ticking with the value it
/// holds where the key comes to name another. Where the dictionary holds no
/// entry for the key the result designates nothing, and its reader is not
/// valid (TIME-1: "A child of a collection ... is an endpoint whether or
/// not it is valid"), until one is added. A result given the designation
/// it holds is not published again (TIME-10).
///
/// It is hgraph's own form of a dictionary's entry by key: the dictionary
/// observed for its membership (`InputActivity::Structural`) and for the
/// key's, the entry's reference read from the input, and an entry whose
/// output forwards to one not bound yet observed through `pending` until it is.
template <class Dictionary, class Key, class Out>
void select_entry(Dictionary& dictionary, const Key& key, EntryWatch& pending, const Out& out) {
    detail::select_entry(dictionary, key.valid() ? key.base().value() : hgraph::ValueView{}, pending, out);
}

/// The logical key held by a node's `ref` result and the forwarding slot
/// it observes, if any (FN-16).
struct KeyDesignation {
    hgraph::Value key;
    EntryWatch watch;
};

/// Refresh the selected key after a dictionary membership or binding
/// change. A missing key can receive a binding without running user code.
template <class Dictionary, class Out>
void refresh_key_designation(Dictionary& dictionary, KeyDesignation& held, const Out& out) {
    detail::select_entry(dictionary, held.key.view(), held.watch, out, true);
}

/// A `return` or `out =` chooses a key once, then follows that logical
/// entry independently of any subsequent change to the key expression.
template <class Dictionary, class Out>
void designate_key(Dictionary& dictionary, const typename Dictionary::key_type& key,
                   KeyDesignation& held, const Out& out) {
    held.key = hgraph::Value{key};
    refresh_key_designation(dictionary, held, out);
}

namespace detail {

/// Make `out` designate position `position` of the growing list `list`: the
/// reference of the child there, or the empty reference where the list does
/// not reach it, published only where it changes (TIME-10).
template <class Out>
void publish_element(const hgraph::TSLInputView& list, i64 position, const Out& out) {
    hgraph::TimeSeriesReference reference = hgraph::TimeSeriesReference::empty();
    if (static_cast<std::size_t>(position) < list.size()) {
        reference = list.at(static_cast<std::size_t>(position)).reference();
    }
    if (!out.valid() || !(out.value().template checked_as<hgraph::TimeSeriesReference>() == reference)) {
        out.set(reference);
    }
}

/// Make `out` designate the child of the growing list `list` that the
/// index `index` names: one below zero is counted from the list's current
/// end, `list[-1]` its last position (EXPR-7, GEN-21). `publish_element`
/// gives the reference of the child there, or the empty reference where
/// the list does not reach the position, published only where it changes
/// (TIME-10).
template <class Out>
void select_element(const hgraph::TSLInputView& list, i64 index, const Out& out) {
    const auto size = static_cast<i64>(list.size());
    publish_element(list, index < 0 ? size + index : index, out);
}

} // namespace detail

/// Refresh the designation of the position `held` of the growing list `list`
/// after the list grew, shrank or was bound again (FN-16: "Readers follow a
/// later rebinding of that endpoint").
template <class List, class Out>
void refresh_element_designation(const List& list, const i64& held, const Out& out) {
    const hgraph::TSLInputView& view = list;
    detail::publish_element(view, held, out);
}

/// `return items[idx]` of a growing list: `index` is read once, as a key is,
/// and the result designates that position of the list, `items`, from then
/// on, where the list has one or comes to. This designation takes an
/// absolute position. A negative position fails with `value.index_out_of_range`;
/// one past its end designates a child that is not valid (TIME-1: "A child
/// of a collection ... is an endpoint whether or not it is valid").
template <class List, class Out>
void designate_element(const List& list, i64 index, i64& held, const Out& out,
                       std::source_location where = std::source_location::current()) {
    if (index < 0) {
        detail::check_absolute_index(index, 0, where);
    }
    held = index;
    refresh_element_designation(list, held, out);
}

/// `values[index]` of a growing list in a graph, by a node of its own
/// that the list and the index wake: its result `out` is made to
/// designate the child `index` names, an index below zero counted from
/// the list's current end (EXPR-7, GEN-21), and an ordinary reader of it
/// observes that child, moving with the position as the list changes.
/// Where the list does not reach the position the result designates
/// nothing, and its reader is not valid, until the list comes to have it
/// (TIME-1). A result given the designation it holds is not published
/// again (TIME-10).
template <class List, class Index, class Out>
void select_element(const List& list, const Index& index, const Out& out) {
    const hgraph::TSLInputView& view = list;
    detail::select_element(view, index.value(), out);
}

/// A call made as the scope it is held in ends, unless that is by a failure
/// leaving it: a node's refresh of the designation it follows, which runs
/// after any handler of the same wake has written its own, so that a reader
/// observes only the final designation (FN-16, TIME-10).
template <class F>
class [[nodiscard]] AfterEval {
  public:
    explicit AfterEval(F call) : call_(std::move(call)), unwinding_(std::uncaught_exceptions()) {}
    AfterEval(const AfterEval&) = delete;
    AfterEval& operator=(const AfterEval&) = delete;
    // A refresh may fail as any publication may; it is skipped where a
    // failure is already leaving the scope.
    ~AfterEval() noexcept(false) {
        if (std::uncaught_exceptions() == unwinding_) {
            call_();
        }
    }

  private:
    F call_;
    int unwinding_;
};

/// `AfterEval` of `call`.
template <class F>
AfterEval<F> after_eval(F call) {
    return AfterEval<F>(std::move(call));
}

/// What the `REF` input among `inputs` at `position` designates
/// (`designation`): each position of a fixed list a `ref` result may
/// designate is followed through a `REF` input of its own, in order, and
/// `position` is one of them, as `designated_position` gives it.
template <class... In>
::hgraph::TimeSeriesReference designation_of(i64 position, const In&... inputs) {
    ::hgraph::TimeSeriesReference found = ::hgraph::TimeSeriesReference::empty();
    i64 at = 0;
    static_cast<void>(((at++ == position ? (found = designation(inputs), true) : false) || ...));
    return found;
}

} // namespace hglrt

/// The state of a generated dictionary selector, registered with hgraph.
template <>
struct hgraph::scalar_descriptor<hglrt::EntryWatch> {
    [[nodiscard]] static constexpr bool is_concrete() noexcept { return true; }
    [[nodiscard]] static const ValueTypeMetaData* value_meta() {
        return TypeRegistry::instance().register_scalar<hglrt::EntryWatch>("hglrt.EntryWatch");
    }
};
