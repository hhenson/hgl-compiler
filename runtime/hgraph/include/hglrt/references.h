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
// it never reads the endpoint designated through it. An operation on a child
// of a reference is an operation on the reference (`ReferenceChild`).
#pragma once

#include <hglrt/calls.h>

#include <hglrt/checked.h>
#include <hglrt/endpoints.h>
#include <hglrt/keyed.h>
#include <hglrt/list_endpoints.h>
#include <hglrt/structs.h>
#include <hglrt/values.h>

#include <hgraph/types/generated.h>

#include <concepts>
#include <cstddef>
#include <exception>
#include <optional>
#include <source_location>
#include <type_traits>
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

/// MAP-2, END-4, END-10: relay a map whole input, preserving whether it
/// holds a reference. An executed designation write uses designation()
/// to publish an empty reference when its source holds none (TIME-7).
template <class In, class Out>
void follow_designation(const In& input, const Out& out) {
    if (input.valid()) {
        out.set(input.value());
    } else if (out.valid()) {
        fn_invalidate(out);
    }
}

// ---- A connection made of separate ones (EXPR-9, EXPR-15, TIME-10) ---------

namespace detail {

/// The reference to a connection of `S` made of separate ones. `made` is
/// hgraph's own, which hgraph first evaluates when a part publishes, and
/// which holds nothing before (hgraph#2578). Until then this reads the same
/// reference of the `parts`, as its graph starts. The parts wake nothing.
template <class S>
struct MadeReference {
    static constexpr auto name = "hgl.made_reference";
    static constexpr bool schedule_on_start = true;

    static void eval(hgraph::In<"made", hgraph::REF<S>, hgraph::InputValidity::Unchecked> made,
                     hgraph::In<"parts", S, hgraph::InputActivity::Passive, hgraph::InputValidity::Unchecked> parts,
                     hgraph::Out<hgraph::REF<S>> out) {
        // hgraph publishes nothing where the output holds an equal reference.
        out.set(made.valid() ? made.value() : parts.base().reference());
    }
};

/// ERR-7, FN-16: where `port` is the `.value` of a capture, or a part of it, and
/// the captured call may return a designation, the connection of that one. So for
/// an argument that crossed into a captured part beside its designation, and for
/// an element of either at a live index or key, which another node selects.
std::optional<hgraph::WiringPortRef> captured_designation(hgraph::Wiring& wiring, const hgraph::WiringPortRef& port);

} // namespace detail

/// `port` as a `REF` input is given it. TIME-10: "a connection given to a
/// `ref` parameter becomes the designation of that connection's endpoint",
/// whatever that holds. `[bid, ask]`, or a struct with a field rebound, is a
/// structural port, with a source of its own for each position, and goes
/// through `MadeReference`. The `.value` of a capture gives the designation that
/// the captured call returned, where it may return one. Any other is itself: hgraph's reference to a
/// single output is present from the start.
template <class S>
hgraph::Port<S> designated(hgraph::Wiring& wiring, const hgraph::Port<S>& port) {
    if (!port.erased().is_structural_source()) {
        if (auto returned = detail::captured_designation(wiring, port.erased())) {
            return hgraph::Port<S>{wiring, std::move(*returned)};
        }
        return port;
    }
    return ::hglrt::shared_node<detail::MadeReference<S>>(wiring, port, port).template as<S>();
}

// ---- A child of a reference (FN-16, TIME-10) -------------------------------
//
// FN-16: "A `ref` parameter and its children, `xs[i]` and `quote.bid`, are
// endpoints, not values: the endpoint operations take them". TIME-10 has the
// operations "observe the reference, not the endpoint: `valid` of a `ref`
// parameter is whether a reference is present, whatever the endpoint it
// designates holds, and nothing of that endpoint is seen through it". So a
// child of a reference is valid, modified and last modified as the reference
// is, and whether a growing list or a dictionary has the child is not seen.

namespace detail {

/// The schema `S` that a `REF<S>` designates an endpoint of.
template <class S>
struct referenced : std::false_type {};
template <class S>
struct referenced<hgraph::REF<S>> : std::true_type {
    using type = S;
};
template <class E>
using referenced_t = typename referenced<schema_of<E>>::type;

/// An endpoint that holds a reference, or a child of one.
template <class E>
concept reference_endpoint = referenced<schema_of<E>>::value;

/// The schema of a dictionary's entries.
template <class S>
struct entries : std::false_type {};
template <class K, class V>
struct entries<hgraph::TSD<K, V>> : std::true_type {
    using type = V;
};

} // namespace detail

/// A child, of schema `S`, of what the reference held by `E` designates. It
/// is copied freely, and is used while the node's own `E` is there.
template <class S, class E>
class ReferenceChild {
  public:
    using schema = hgraph::REF<S>;

    explicit ReferenceChild(const E& reference) : reference_(&reference) {}

    /// The same reference, for a child of this child.
    template <class T>
    [[nodiscard]] ReferenceChild<T, E> of() const {
        return ReferenceChild<T, E>{*reference_};
    }

    [[nodiscard]] bool valid() const { return fn_valid(*reference_); }
    [[nodiscard]] bool modified() const { return fn_modified(*reference_); }
    [[nodiscard]] auto last_modified_time() const { return reference_->last_modified_time(); }

    /// The endpoint that holds the reference.
    [[nodiscard]] const E& reference() const { return *reference_; }

  private:
    const E* reference_;
};

/// `last_modified` of a child of a reference is the reference's own (TIME-10).
template <class S, class E>
std::optional<datetime> fn_last_modified(const ReferenceChild<S, E>& child) {
    return fn_last_modified(child.reference());
}

namespace detail {

/// The child of schema `S` of the reference `parent`.
template <class S, class E>
auto reference_child(const E& parent) {
    if constexpr (requires { parent.template of<S>(); }) {
        return parent.template of<S>();
    } else {
        return ReferenceChild<S, E>{parent};
    }
}

} // namespace detail

/// `quote.bid` or `pair[1]` of a reference.
template <std::size_t I, class E>
    requires detail::reference_endpoint<E>
auto child(const E& parent) {
    return detail::reference_child<typename detail::field_of<I, detail::referenced_t<E>>::schema>(parent);
}

/// `items[index]` of a reference. The size of a fixed list is its type's, so
/// an index outside one fails as it does for any fixed list (EXPR-3).
template <class E>
    requires(detail::reference_endpoint<E> && detail::list_schema<detail::referenced_t<E>>::value)
auto child(const E& parent, i64 index, std::source_location where = std::source_location::current()) {
    using Shape = detail::list_schema<detail::referenced_t<E>>;
    if constexpr (!Shape::growing) {
        static_cast<void>(detail::list_position(index, Shape::size, where));
    }
    return detail::reference_child<typename Shape::element>(parent);
}

/// `book[key]` of a reference.
template <class E, class K>
    requires(detail::reference_endpoint<E> && detail::entries<detail::referenced_t<E>>::value)
auto keyed_child(const E& parent, const K&) {
    return detail::reference_child<typename detail::entries<detail::referenced_t<E>>::type>(parent);
}
template <class E, class K>
    requires detail::reference_endpoint<E>
bool keyed_entry_valid(const E& parent, const K&) {
    return fn_valid(parent);
}
template <class E, class K>
    requires detail::reference_endpoint<E>
bool keyed_entry_modified(const E& parent, const K&) {
    return fn_modified(parent);
}
template <class E, class K>
    requires detail::reference_endpoint<E>
std::optional<datetime> keyed_entry_last_modified(const E& parent, const K&) {
    return fn_last_modified(parent);
}
template <class E, class K>
    requires detail::reference_endpoint<E>
bool keyed_entry_all_valid(const E& parent, const K&) {
    return fn_valid(parent);
}

/// `all_valid` of a reference or a child of one: whether a reference is
/// present, as `valid` of it is. No child of the endpoint is seen through it.
template <class E>
    requires detail::reference_endpoint<E>
bool fn_all_valid(const E& reference) {
    return fn_valid(reference);
}

/// Gives the `ref` result `out` the designation `reference`, or hgraph no write
/// where the result holds it already (TIME-7). An expired target compares equal
/// to none, so a copy of what is held is asked first whether it still has one:
/// the loss is a change that the result has not published (TIME-10).
template <class O>
void publish_designation(const O& out, const hgraph::TimeSeriesReference& reference) {
    if (fn_valid(out)) {
        hgraph::TimeSeriesReference before = out.value().template checked_as<hgraph::TimeSeriesReference>();
        if (!before.release_expired_peers() &&
            (before == reference || (before.is_empty() && reference.is_empty()))) {
            return;
        }
    }
    out.set(reference);
}

namespace detail {

/// A `ref` result as a refresh writes it: a repeat is no write.
template <class O>
struct RefreshedReference {
    const O& out;

    void set(const hgraph::TimeSeriesReference& reference) const { publish_designation(out, reference); }
};

} // namespace detail

/// The input a `ref` result follows, in one evaluation of its node (FN-16).
/// The number is the node's state, -1 for none, and each write or clear of the
/// result assigns it. One that did decides over the refresh of that
/// evaluation, also where it gave the designation held before (TIME-7).
class FollowedInput {
  public:
    explicit FollowedInput(i64& state) : state_(state) {}
    FollowedInput(const FollowedInput&) = delete;

    FollowedInput& operator=(i64 input) {
        state_ = input;
        written_ = true;
        return *this;
    }

    /// Whether a handler of this evaluation wrote or cleared the result.
    [[nodiscard]] bool written() const { return written_; }

    friend bool operator==(const FollowedInput& followed, i64 input) { return followed.state_ == input; }

  private:
    i64& state_;
    bool written_{};
};

/// The evaluation of a node that can write its `ref` result more than once
/// (TIME-7, END-5, FN-16). It stands for `out_` in the handlers, takes each
/// designation and each clear in order, and gives hgraph the last of them once,
/// when the handlers have ended or one has failed (ERR-8). A repeat of the
/// designation that the result held before gives hgraph no write, and the first
/// write after a live target expired is one (TIME-10). Which input the result
/// follows from here is the node's state (`FollowedInput`). Each write sets it, a
/// repeat too, so a later rebinding moves the result by the input written last.
template <class O>
class ReferenceEvaluation {
  public:
    using schema = schema_of<O>;

    explicit ReferenceEvaluation(const O& output) : output_(output) {}

    /// Whether the writes so far leave a reference, the empty one too (TIME-10).
    [[nodiscard]] bool valid() const { return held_.has_value() || (!cleared_ && fn_valid(output_)); }

    /// What the result was as the evaluation began, which its writes do not
    /// move (END-6).
    [[nodiscard]] std::optional<datetime> last_modified() const { return fn_last_modified(output_); }

    /// Takes a designation. It is `const` as hgraph's own output's is, since
    /// what designates is given either.
    void set(const hgraph::TimeSeriesReference& reference) const {
        if (cleared_) {
            Invalidation mark;
            mark.mark();
            mark.designate();
        }
        held_ = reference;
    }

    /// `invalidate(out)`: drops what the evaluation wrote (END-4).
    void invalidate() {
        held_.reset();
        cleared_ = true;
    }

    /// Gives `handlers` the evaluation, then hgraph what they leave.
    template <class F>
    void run(F&& handlers) {
        detail::run_and_commit(*this, handlers, [this] {
            if (held_) {
                publish_designation(output_, *held_);
            } else if (cleared_ && fn_valid(output_)) {
                fn_invalidate(output_);
            }
        });
    }

  private:
    const O& output_;
    mutable std::optional<hgraph::TimeSeriesReference> held_;
    bool cleared_{};
};

/// END-4: drop this evaluation's designations and mark the result cleared.
template <class O>
void fn_invalidate(ReferenceEvaluation<O>& out) {
    out.invalidate();
}

/// END-6: the node's own writes do not move the time of its result.
template <class O>
std::optional<datetime> fn_last_modified(const ReferenceEvaluation<O>& out) {
    return out.last_modified();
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
/// Slots can move or be reused between evaluations. Only the key survives
/// removal and rebinding as the identity of the input path to passivate.
struct EntryWatch {
    std::optional<hgraph::Value> key;

    void clear(hgraph::TSDInputView& entries) {
        if (key) {
            entries.make_passive_at(key->view());
            key.reset();
        }
    }
};

namespace detail {

/// Select a logical dictionary entry through a structural input. A
/// forwarding slot without a binding has to be observed until it binds.
/// A node's held key also follows later changes to a forwarding binding.
template <class K, class Out>
void select_entry(hgraph::TSDInputView& entries, const hgraph::ValueView& wanted,
                  EntryWatch& watch, const Out& out, bool follow_rebinding = false) {
    // TIME-10, IDX-6: only a valid key watches for an entry to appear.
    // Both an invalid key and an absent entry release any pending child.
    std::size_t slot = hgraph::TS_DATA_NO_CHILD_ID;
    if (wanted.valid()) {
        entries.base().make_key_active(wanted);
        slot = entries.find_slot(wanted);
    }
    // Resolve both keys in this evaluation so the dictionary decides equality.
    if (watch.key && (slot == hgraph::TS_DATA_NO_CHILD_ID || entries.find_slot(watch.key->view()) != slot)) {
        watch.clear(entries);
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
            if (!watch.key) {
                watch.key.emplace(wanted.checked_as<K>());
            }
            entry.make_active();
        } else {
            watch.clear(entries);
        }
    }
    // TIME-10: hgraph suppresses repeats, but the first write over an
    // expired peer is a change even though that peer already reads empty.
    out.set(reference);
}

/// Whether `S` is one endpoint that holds a whole value, `TS<T>`.
template <class S>
struct leaf_schema : std::false_type {};
template <class T>
struct leaf_schema<hgraph::TS<T>> : std::true_type {};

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
    using S = schema_of<Key>;
    using K = typename Dictionary::key_type;
    if constexpr (is_keyed<K>::value && !std::is_same_v<S, hgraph::TS<K>>) {
        // TYPE-25.4: any value of a key with parts finds its entry.
        hgraph::Value wanted;
        if (auto held = whole<S>::read(key); held.has_value()) {
            const K selected{*std::move(held)};
            detail::check_selected_key(selected);
            wanted = hgraph::Value{selected};
        }
        detail::select_entry<K>(dictionary, wanted.view(), pending, out);
    } else if constexpr (detail::leaf_schema<S>::value) {
        detail::select_entry<typename Dictionary::key_type>(
            dictionary, key.valid() ? key.base().value() : hgraph::ValueView{}, pending, out);
    } else {
        // TIME-1: a struct, a tuple or a list names an entry once it can be
        // read whole, and none while it cannot.
        hgraph::Value wanted;
        if (std::optional<schema_value_t<S>> held = whole<S>::read(key)) {
            wanted = hgraph::Value{*std::move(held)};
        }
        detail::select_entry<typename Dictionary::key_type>(dictionary, wanted.view(), pending, out);
    }
}

/// The logical key held by a node's `ref` result and the forwarding slot
/// it observes, if any (FN-16).
struct KeyDesignation {
    hgraph::Value key;
    EntryWatch watch;
};

/// Refresh the selected key after a dictionary membership or binding
/// change. A missing key can receive a binding without running user code.
/// A designation that stays is no write.
template <class Dictionary, class Out>
void refresh_key_designation(Dictionary& dictionary, KeyDesignation& held, const Out& out) {
    detail::select_entry<typename Dictionary::key_type>(dictionary, held.key.view(), held.watch,
                                                        detail::RefreshedReference<Out>{out}, true);
}

/// A `return` or `out =` chooses a key once, then follows that logical
/// entry independently of any subsequent change to the key expression.
template <class Dictionary, class Out>
void designate_key(Dictionary& dictionary, const typename Dictionary::key_type& key,
                   KeyDesignation& held, const Out& out) {
    detail::check_selected_key(key);
    held.key = hgraph::Value{key};
    detail::select_entry<typename Dictionary::key_type>(dictionary, held.key.view(), held.watch, out, true);
}

namespace detail {

/// Make `out` designate position `position` of the growing list `list`: the
/// reference of the child there, or the empty reference where the list does
/// not reach it. hgraph publishes it only where it changes, the first write over
/// an expired target among the changes (TIME-10).
template <class Out>
void publish_element(const hgraph::TSLInputView& list, i64 position, const Out& out) {
    hgraph::TimeSeriesReference reference = hgraph::TimeSeriesReference::empty();
    if (position >= 0 && static_cast<std::size_t>(position) < list.size()) {
        reference = list.at(static_cast<std::size_t>(position)).reference();
    }
    out.set(reference);
}

/// Make `out` designate the child of the growing list `list` that the
/// index `index` names: one below zero is counted from the list's current
/// end, `list[-1]` its last position (EXPR-7, GEN-21). `publish_element`
/// gives the reference of the child there, or the empty reference where
/// the list does not reach the position, published only where it changes
/// (TIME-10).
template <class Out>
void select_element(const hgraph::TSLInputView& list, i64 index, const Out& out) {
    publish_element(list, read_index(index, list.size()).value_or(-1), out);
}

} // namespace detail

/// Refresh the designation of the child that the index `held` names of the
/// growing list `list`, after the list grew, shrank or was bound again
/// (FN-16: "Readers follow a later rebinding of that endpoint"). An index
/// below zero is counted from the end the list has now, so that `xs[-1]`
/// moves to the new last position when `xs` grows (TIME-10). A designation that
/// stays is no write.
template <class List, class Out>
void refresh_element_designation(const List& list, const i64& held, const Out& out) {
    const hgraph::TSLInputView& view = list;
    detail::select_element(view, held, detail::RefreshedReference<Out>{out});
}

/// `return items[idx]` of a growing list: `index` is read once, as a key is,
/// and the result designates the child it names of the list, `items`, from
/// then on, where the list has one or comes to. The index is kept as it is
/// written: one below zero counts from the list's current end (EXPR-7). One
/// outside the list gives the empty designation until the list reaches it
/// (TIME-10).
template <class List, class Out>
void designate_element(const List& list, i64 index, i64& held, const Out& out) {
    held = index;
    const hgraph::TSLInputView& view = list;
    detail::select_element(view, held, out);
}

/// `values[index]` of a growing list in a graph, by a node of its own
/// that the list and the index wake: its result `out` is made to
/// designate the child `index` names, an index below zero counted from
/// the list's current end (EXPR-7, GEN-21), and an ordinary reader of it
/// observes that child, moving with the position as the list changes.
/// Where the index is invalid or the list does not reach the position the result designates
/// nothing, and its reader is not valid, until the list comes to have it
/// (TIME-1). A result given the designation it holds is not published
/// again (TIME-10).
template <class List, class Index, class Out>
void select_element(const List& list, const Index& index, const Out& out) {
    const hgraph::TSLInputView& view = list;
    if (!index.valid()) {
        detail::publish_element(view, -1, out);
        return;
    }
    detail::select_element(view, index.value(), out);
}

/// The names of the nodes that select an entry of a dictionary and an element of
/// a growing list. A capture knows by them a node that designates an element of
/// its first input (`capture.cpp`).
inline constexpr auto selected_entry_name = "hgl.selected_entry";
inline constexpr auto selected_element_name = "hgl.selected_element";

/// The node of `dictionary[key]` in a graph (`select_entry`). `Key` is the
/// form of the connection the key is given as, and `Entry` of what is read.
/// It is one type wherever the selection is written, so equal selections in
/// one graph are one node (FN-3).
template <class Dictionary, class Key, class Entry>
struct SelectedEntry {
    static constexpr auto name = selected_entry_name;

    static void start(hgraph::State<EntryWatch> state) { state.set(EntryWatch{}); }

    static void eval(hgraph::In<"dictionary", Dictionary, hgraph::InputActivity::Structural,
                                hgraph::InputValidity::Unchecked>
                         dictionary,
                     hgraph::In<"key", Key, hgraph::InputValidity::Unchecked> key, hgraph::State<EntryWatch> state,
                     hgraph::Out<hgraph::REF<Entry>> out) {
        ::hglrt::select_entry(dictionary, key, state.modify(), out);
    }
};

/// The node of `values[index]` of a growing list in a graph
/// (`select_element`), one type wherever it is written, as `SelectedEntry`.
template <class List, class Index, class Element>
struct SelectedElement {
    static constexpr auto name = selected_element_name;

    static void eval(hgraph::In<"list", List, hgraph::InputValidity::Unchecked> list,
                     hgraph::In<"index", Index, hgraph::InputValidity::Unchecked> index,
                     hgraph::Out<hgraph::REF<Element>> out) {
        ::hglrt::select_element(list, index, out);
    }
};

/// A call made as the scope it is held in ends, also where a failure leaves it:
/// a node's refresh of the designation it follows, which runs after any handler
/// of the same wake has written its own, so that a reader observes only the
/// final designation (FN-16, TIME-10). A captured part that fails ends with what
/// it designates in that cycle, a rebinding in it included (ERR-8).
template <class F>
class [[nodiscard]] AfterEval {
  public:
    explicit AfterEval(F call) : call_(std::move(call)), unwinding_(std::uncaught_exceptions()) {}
    AfterEval(const AfterEval&) = delete;
    AfterEval& operator=(const AfterEval&) = delete;
    // A refresh may fail as any publication may.
    ~AfterEval() noexcept(false) {
        if (std::uncaught_exceptions() == unwinding_) {
            call_();
            return;
        }
        try {
            call_();
        } catch (...) {
            // ERR-17: the failure already leaving the scope came first, and is
            // the one reported.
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
