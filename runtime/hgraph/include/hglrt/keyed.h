// The temporal form of a set and of a dictionary (TYPE-9: "dictionaries to
// keyed children, and sets to membership"): hgraph's `TSS<K>` and
// `TSD<K, V>`, each entry of a dictionary a child of its value's own form.
//
// What the generated code calls of them is here: the read of one whole
// (TIME-1), what it published in the cycle as HGL's `delta<T>` (END-3,
// TYPE-16), `all_valid` of a dictionary (TIME-9), a dictionary's entry read
// and given to an endpoint operation in a hook (TIME-1, EXPR-7), a
// publication whole or as a delta (TIME-7), and the invalidation of one
// (END-4). A publication is
// hgraph's own: a value given whole is hgraph's whole write of it
// (`apply_current_value`), and a delta is hgraph's write of that change
// (`apply_delta`), each converted to hgraph's value first. Under TIME-7,
// a set given the members it holds,
// and an empty dictionary given to a valid empty one, is no tick; each entry
// of a dictionary given whole is published, the same value again included; a
// delta that names no change, or whose every removal names what is not held,
// ticks only where it makes the value valid; and two deltas written in one
// evaluation are one change. Two keys a delta names are one where hgraph's
// set or dictionary takes them as one (TYPE-16).
//
// A set's element and a dictionary's key are a type hgraph holds as a value
// of its own (a scalar, an enum), and a dictionary's value is one whose form
// this header converts: a scalar's or an atomic struct's (`TS<T>`), a
// nullable's (`TS<Optional<T>>`, nullables.h), a set's or a dictionary's; or a
// struct's, a tuple's or a list's, each published through its own form's
// `publisher` (`published_by_parts`).
// An entry's delta is its form's (`endpoint_read<V>::delta_type`): an atomic
// struct's is the whole struct (TYPE-16), where `delta_t` of the struct, the
// C++ value of both, is its own, field by field. The
// order of a temporal set's or dictionary's members is hgraph's; the
// `hglrt::set` and `hglrt::dict` they are read into promise none (CTRL-12).
//
// A trace's cell written whole of a set or a dictionary is published as its
// change from what the trace's earlier cells left (TST-9), as hgraph would
// publish it: the members added and removed, and for a dictionary each entry
// it gives and the keys it leaves out (`testing::detail::Publisher`).
#pragma once

#include <hglrt/checked.h>
#include <hglrt/collection_operations.h>
#include <hglrt/collections.h>
#include <hglrt/endpoints.h>
#include <hglrt/key_sets.h>
#include <hglrt/key_forwards.h>
#include <hglrt/key_parts.h>
#include <hglrt/key_ticks.h>
#include <hglrt/part_writes.h>
#include <hglrt/structs.h>
#include <hglrt/traces.h>
#include <hglrt/value_text.h>
#include <hglrt/values.h>
#include <hglrt/windows.h>

#include <hgraph/types/generated.h>
#include <hgraph/types/time_series/ts_delta.h>
#include <hgraph/types/value/value_builder.h>

#include <algorithm>
#include <cstddef>
#include <functional>
#include <memory>
#include <optional>
#include <source_location>
#include <string>
#include <tuple>
#include <type_traits>
#include <utility>
#include <vector>

namespace hglrt {

/// What an HGL value of the temporal form `Schema` is, and how it goes to
/// and from hgraph: `type`, the C++ type of the value; `read(endpoint, where)`, the
/// value a valid endpoint of the form holds, whole; `whole(value)`, hgraph's
/// value of it, which hgraph publishes whole; and `change(delta)`, hgraph's
/// canonical delta of a `delta_t<type>`, which hgraph publishes as that
/// change. A dictionary reads and writes each entry through its value's form.
/// A form `published_by_parts` uses its publisher for each entry, including
/// where a change needs the entry's held value.
template <class Schema>
struct keyed_form;

namespace keyed_detail {
/// Whether `S` is the form of a struct, a tuple or a list, whose parts have
/// forms of their own, or of a nullable of one.
template <class S>
concept composite = detail::bundle<S> || detail::list_schema<S>::value || detail::null_or_schema<S>::value;

/// Whether a dictionary's entry of the form `S` is published through its own
/// form's `publisher`: a struct, a tuple or a list, and a dictionary of such
/// at any depth. hgraph's delta of a list has no word for what HGL's may say,
/// a size to shrink by among it (TYPE-16), so no hgraph value is made of one.
template <class S>
struct published_by_parts : std::bool_constant<composite<S>> {};
// TYPE-3, TYPE-9: write each whole leaf to the entry's polymorphic TS.
// A MapBuilder with the parent's exact binding loses the leaf's fields.
template <abstract_value A>
struct published_by_parts<hgraph::TS<A>> : std::true_type {};
template <class K, class V>
struct published_by_parts<hgraph::TSD<K, V>> : published_by_parts<V> {};

/// TYPE-9: an atomic entry or its delta can contain an abstract field
/// several levels down. Realize the map and its elements in the same graph.
inline hgraph::ValueTypeRef binding_of(const hgraph::ValueTypeMetaData* meta) {
    return hgraph::value_type_for_wiring(meta);
}

/// Calls `found` with each slot that hgraph's `range` gives, until a call is
/// true, and says whether one was. It goes from one candidate to the next where
/// the range can `seek`, and looks at each slot otherwise.
template <class R, class F>
bool any_slot(const R& range, F&& found) {
    for (std::size_t slot = 0; slot < range.limit; ++slot) {
        if (range.seek != nullptr) {
            slot = range.seek(range.context, range.memory, slot);
            if (slot >= range.limit) {
                break;
            }
        }
        detail::count_slot();
        if ((range.predicate == nullptr || range.predicate(range.context, range.memory, slot)) && found(slot)) {
            return true;
        }
    }
    return false;
}

/// Calls `found` with the key and the child of each entry of the dictionary
/// `view` that ticked in the cycle, until a call is true, and says whether one
/// was (END-3). The `modified_items` of hgraph's typed view looks at every
/// slot, and that of the view under it only at those that changed (hgraph#2274).
template <class D, class F>
bool any_modified_entry(const D& view, F&& found) {
    const auto search = [&](const auto& untyped) {
        return any_slot(untyped.modified_items(), [&](std::size_t slot) {
            const auto child = view.at_slot(slot);
            return found(view.key_at_slot(slot), child);
        });
    };
    if constexpr (std::is_base_of_v<hgraph::TSDInputView, D>) {
        return search(static_cast<const hgraph::TSDInputView&>(view));
    } else if constexpr (std::is_base_of_v<hgraph::TSDOutputView, D>) {
        return search(static_cast<const hgraph::TSDOutputView&>(view));
    } else {
        for (const auto& [key, child] : view.modified_items()) {
            if (found(key, child)) {
                return true;
            }
        }
        return false;
    }
}

/// Whether an endpoint of the form `S` can be read whole wherever it is valid
/// (TIME-1): a scalar, an atomic, a set, and a dictionary of such.
template <class S>
inline constexpr bool whole_where_valid = false;
template <class T>
inline constexpr bool whole_where_valid<hgraph::TS<T>> = true;
template <class K>
inline constexpr bool whole_where_valid<hgraph::TSS<K>> = true;
template <class K, class V>
inline constexpr bool whole_where_valid<hgraph::TSD<K, V>> = whole_where_valid<V>;

/// Calls `found` with the slot of each entry that the dictionary `view` holds a
/// value in, until a call is true, and says whether one was. These are the
/// entries that a whole read gives (TIME-1).
template <class D, class F>
bool any_held_entry(const D& view, F&& found) {
    if constexpr (whole_where_valid<typename D::schema>) {
        return any_slot(view.valid_keys(), found);
    } else {
        return any_slot(view.valid_items(),
                        [&](std::size_t slot) { return fn_valid(view.at_slot(slot)) && found(slot); });
    }
}

/// The time-series schema hgraph has for `Schema`.
template <class Schema>
const hgraph::TSValueTypeMetaData* ts_meta() {
    return hgraph::schema_descriptor<Schema>::ts_meta();
}

/// `element`, a member or a key as an hgraph view gives it, as a `K`: an
/// input's typed view gives a `K` (or vector<bool>'s proxy for Boolean
/// membership), and an output's an erased value (TYPE-9, TIME-1).
template <class K, class Element>
K key_of(const Element& element) {
    if constexpr (std::is_same_v<std::remove_cvref_t<Element>, K> ||
                  (std::is_same_v<K, bool> &&
                   std::is_same_v<std::remove_cvref_t<Element>, std::vector<bool>::reference>)) {
        return element;
    } else {
        return element.template checked_as<K>();
    }
}

/// hgraph's set of `members`, of the element type `K`.
template <class K, class Members>
hgraph::Value set_value(const Members& members) {
    hgraph::SetBuilder built{binding_of(hgraph::scalar_descriptor<K>::value_meta())};
    for (const K& member : members) {
        static_cast<void>(built.insert(member));
    }
    return built.build();
}
} // namespace keyed_detail

/// A window's dictionary entry holds its samples, with only the arrival
/// in an updated entry (TYPE-11, TYPE-16).
template <class S>
    requires detail::is_window<S>::value
struct keyed_form<S> {
    using type = schema_value_t<S>;
    using arrival = typename endpoint_read<S>::delta_type;

    static hgraph::Value whole(const type& samples) { return detail::window_samples<S>(samples); }

    static hgraph::Value change(const arrival& value) {
        // TYPE-11: hgraph interprets an authored window delta as a push,
        // computing eviction from the receiving window's own history.
        return hgraph::Value{detail::window_arrival<typename S::value_type>::value(value)};
    }
};

/// A scalar's form, `TS<T>`, as a dictionary's entry, and an atomic
/// struct's: a value published whole, whose delta is itself (TYPE-16).
template <class T>
struct keyed_form<hgraph::TS<T>> {
    // TYPE-6, TYPE-9: keep the HGL value in dictionaries and their deltas.
    // Only hgraph's map builder needs the scalar's storage representation.
    using type = schema_value_t<hgraph::TS<T>>;

    static hgraph::Value whole(const type& value) {
        return hgraph::Value{schema_value<hgraph::TS<T>>::pack(value)};
    }
    static hgraph::Value change(const type& value) { return whole(value); }
};

/// An atomic of a nullable composite's form, `TS<std::optional<T>>`
/// (nullables.h): the whole optional, whose delta holds it (TYPE-16).
template <class T>
struct keyed_form<hgraph::TS<std::optional<T>>> {
    using type = std::optional<T>;

    static hgraph::Value whole(const type& value) { return hgraph::Value{value}; }
    static hgraph::Value change(const nullable_delta<T, T>& delta) { return hgraph::Value{delta.value}; }
};

/// A nullable's form, `TS<Optional<T>>` (nullables.h), as a dictionary's
/// entry: the value it holds, which holds nothing for a published null
/// (TYPE-14, TYPE-15). Its delta holds the same (TYPE-16).
template <class T>
struct keyed_form<hgraph::TS<hgraph::Optional<T>>> {
    using type = std::optional<T>;

    /// hgraph's optional value of it, a present payload or a held
    /// nothing, as a nullable publishes whole (TIME-7, TYPE-15).
    static hgraph::Value whole(const std::optional<T>& value) {
        const auto* schema = keyed_detail::ts_meta<hgraph::TS<hgraph::Optional<T>>>();
        hgraph::Value built{keyed_detail::binding_of(schema->value_schema)};
        if (value.has_value()) {
            const hgraph::MutableOptionalView optional = built.view().as_optional().begin_mutation();
            const hgraph::Value payload{*value};
            optional.emplace(payload.view());
        }
        return built;
    }

    static hgraph::Value change(const nullable_delta<T, delta_t<T>>& delta) { return whole(delta.value); }
};

/// A set's form, `TSS<K>` (TYPE-9: "sets to membership").
template <class K>
struct keyed_form<hgraph::TSS<K>> {
    using type = set<K>;

    template <class E>
    static set<K> read(const E& endpoint) {
        set<K> held;
        for (const auto& member : endpoint.values()) {
            detail::count_copy();
            held.insert(keyed_detail::key_of<K>(member));
        }
        return held;
    }

    static hgraph::Value whole(const set<K>& value) { return keyed_detail::set_value<K>(value); }

    /// hgraph's `Bundle{added, removed}` of `delta`.
    static hgraph::Value change(const set_delta<K>& delta) {
        hgraph::BundleBuilder built{
            keyed_detail::binding_of(keyed_detail::ts_meta<hgraph::TSS<K>>()->delta_value_schema)};
        built.set("added", keyed_detail::set_value<K>(delta.added));
        built.set("removed", keyed_detail::set_value<K>(delta.removed));
        return built.build();
    }
};

/// A dictionary's form, `TSD<K, V>` (TYPE-9: "dictionaries to keyed
/// children"), each entry a child of the value's form `V`.
template <class K, class V>
struct keyed_form<hgraph::TSD<K, V>> {
    using value_type = typename keyed_form<V>::type;
    using type = dict<K, value_type>;
    using delta_type = dict_delta<K, value_type, typename endpoint_read<V>::delta_type>;

    /// The entries that are valid, each read whole: "A dictionary ... holds
    /// what it holds" (TIME-1).
    template <class E>
    static std::optional<type> held(const E& endpoint) {
        type held;
        for (const auto& [key, child] : detail::viewed(endpoint).valid_items()) {
            if (!fn_valid(child)) {
                continue;
            }
            auto entry = hglrt::whole<V>::read(child);
            if (!entry.has_value()) {
                return std::nullopt;
            }
            detail::count_copy();
            held.insert_or_assign(keyed_detail::key_of<K>(key), std::move(*entry));
        }
        return held;
    }

    /// hgraph's map of `value`, each entry hgraph's value of its own form.
    static hgraph::Value whole(const type& value) {
        const auto* schema = keyed_detail::ts_meta<V>();
        hgraph::MapBuilder built{keyed_detail::binding_of(hgraph::scalar_descriptor<K>::value_meta()),
                                 keyed_detail::binding_of(schema->value_schema)};
        for (const auto& [key, entry] : value) {
            const hgraph::Value written_key{key};
            const hgraph::Value written = keyed_form<V>::whole(entry);
            built.set_item(written_key.view(), written.view());
        }
        return built.build();
    }

    /// hgraph's `Bundle{removed, modified}` of `delta`, each entry updated
    /// as its own form's delta.
    static hgraph::Value change(const delta_type& delta) {
        // TYPE-11, TYPE-16: use authored deltas down the whole path so
        // that a window can carry an arrival without a history snapshot.
        const auto* schema = keyed_detail::ts_meta<V>();
        hgraph::MapBuilder modified{keyed_detail::binding_of(hgraph::scalar_descriptor<K>::value_meta()),
                                    keyed_detail::binding_of(schema->authored_delta_schema)};
        for (const auto& [key, entry] : delta.updated) {
            const hgraph::Value written_key{key};
            const hgraph::Value written = keyed_form<V>::change(entry);
            modified.set_item(written_key.view(), written.view());
        }
        hgraph::BundleBuilder built{
            keyed_detail::binding_of(keyed_detail::ts_meta<hgraph::TSD<K, V>>()->authored_delta_schema)};
        built.set("removed", keyed_detail::set_value<K>(delta.removed));
        built.set("modified", modified.build());
        // HGL ignores removals that name keys the dictionary does not hold.
        built.set("removed_strict", keyed_detail::set_value<K>(set<K>{}));
        return built.build();
    }
};

/// A set read whole, as the part of a collection or through a bound child.
template <class K>
struct schema_value<hgraph::TSS<K>> {
    using type = set<K>;
};
template <class K>
struct whole<hgraph::TSS<K>> {
    static constexpr const char* read_error(const auto&) {
        return "a set or a dictionary that is not valid is read whole";
    }

    static bool can_read(const auto& endpoint) { return fn_valid(endpoint); }

    template <class E>
    static std::optional<set<K>> read(const E& endpoint) {
        if (!fn_valid(endpoint)) {
            return std::nullopt;
        }
        return keyed_form<hgraph::TSS<K>>::read(detail::viewed(endpoint));
    }
};

/// A dictionary read whole. A wholly unset entry is omitted, and a valid
/// entry that cannot be read whole fails the read (TIME-1, ERR-14).
template <class K, class V>
struct schema_value<hgraph::TSD<K, V>> {
    using type = typename keyed_form<hgraph::TSD<K, V>>::type;
};
template <class K, class V>
struct whole<hgraph::TSD<K, V>> {
    // TIME-1: a valid dictionary can hold a valid entry with an unset part.
    static const char* read_error(const auto& endpoint) {
        if (fn_valid(endpoint)) {
            return "a dictionary read whole has an incomplete entry";
        }
        return "a set or a dictionary that is not valid is read whole";
    }

    /// TIME-1: a valid entry with a part that has no value fails the read.
    template <class E>
    static bool can_read(const E& endpoint) {
        if (!fn_valid(endpoint)) {
            return false;
        }
        if constexpr (keyed_detail::whole_where_valid<V>) {
            return true;
        } else {
            const auto& view = detail::viewed(endpoint);
            return !keyed_detail::any_held_entry(
                view, [&](std::size_t slot) { return !detail::readable(view.at_slot(slot)); });
        }
    }

    template <class E>
    static std::optional<schema_value_t<hgraph::TSD<K, V>>> read(const E& endpoint) {
        if (!fn_valid(endpoint)) {
            return std::nullopt;
        }
        return keyed_form<hgraph::TSD<K, V>>::held(endpoint);
    }
};

/// The form of a struct, a tuple (structs.h) or a list (list_endpoints.h) as
/// a dictionary's entry. The entry reads and publishes through its own
/// `whole` and `publisher` (TIME-1, TIME-7).
template <class S>
    requires keyed_detail::composite<S>
struct keyed_form<S> {
    using type = schema_value_t<S>;
};

namespace keyed_detail {
/// What a set's reader gained and lost by a sample in the cycle.
struct MemberMove {
    std::vector<hgraph::Value> added;
    std::vector<hgraph::Value> removed;
};

/// CTRL-13.3, TIME-10: the change from the members that the reader of `view`
/// held before the cycle to those it holds now, whatever either set did in the
/// cycle, a clear of the one left behind included. A sample of the set that it has
/// already gives what that set changed. None where nothing is sampled, and where
/// the reader had no set.
std::optional<MemberMove> members_moved(const hgraph::TSSInputView& view);
} // namespace keyed_detail

/// A set's endpoint (END-3, TYPE-16): its delta is "`added` and `removed`,
/// each a `set<K>`", what hgraph's set added and removed in the cycle, or what
/// a sample changed for the reader (CTRL-13.3).
template <class K>
struct endpoint_read<hgraph::TSS<K>> {
    using delta_type = set_delta<K>;

    template <class E>
    static set_delta<K> delta(const E& endpoint) {
        set_delta<K> change;
        const auto& view = detail::viewed(endpoint);
        if constexpr (requires { keyed_detail::members_moved(view); }) {
            if (const auto move = keyed_detail::members_moved(view)) {
                for (const auto& member : move->added) {
                    change.added.insert(keyed_detail::key_of<K>(member.view()));
                }
                for (const auto& member : move->removed) {
                    change.removed.insert(keyed_detail::key_of<K>(member.view()));
                }
                return change;
            }
        }
        for (const auto& member : view.added()) {
            change.added.insert(keyed_detail::key_of<K>(member));
        }
        for (const auto& member : view.removed()) {
            change.removed.insert(keyed_detail::key_of<K>(member));
        }
        return change;
    }

    /// The same in a list that the reader was given in this cycle (TIME-10): what the
    /// reader's set gained and lost is what its delta says already (CTRL-13.3).
    template <class E>
    static set_delta<K> delta(const E& endpoint, detail::taking) {
        return delta(endpoint);
    }
    static bool taken_names_change(const delta_type& change) {
        return !change.added.empty() || !change.removed.empty();
    }

    /// CTRL-13.1, TYPE-16c: false where the reader samples a set with the
    /// members it held. A set that is not sampled can publish an empty change.
    template <class E>
    static bool names_change(const E& endpoint) {
        const auto& view = detail::viewed(endpoint);
        if constexpr (requires { keyed_detail::members_moved(view); }) {
            const auto move = keyed_detail::members_moved(view);
            return !move.has_value() || !move->added.empty() || !move->removed.empty();
        } else {
            return true;
        }
    }
};

namespace keyed_detail {
/// TIME-7, TIME-10: the keys that had a value for the reader of `view` before this
/// cycle's sample and have none now, whether or not the key is there (SET-1). The
/// dictionary may be another one, or the one that it had already (CTRL-13.2).
std::vector<hgraph::Value> keys_lost_by_a_switch(const hgraph::TSDInputView& view);

/// CTRL-13.5: the original publication of a branch-owned dictionary on
/// restart, before the switch can replace its windows with samples.
std::optional<hgraph::TSInputView> restarted_dictionary(const hgraph::TSInputView& dictionary);

/// CTRL-13.5, CTRL-13.6: whether the selected dictionary had no value
/// before this cycle's publication of its own window arrivals.
bool was_vacant_dictionary(const hgraph::TSInputView& dictionary);

/// Give `take` each key of the dictionary `view`, whose entries have the form
/// `V`, that lost its value in the cycle (TIME-7, END-5). A key without a value
/// can leave, which loses none, and an entry can lose its value while its key
/// stays (SET-1, MAP-10), so hgraph's changes of the key set do not tell. Its
/// `removed_keys` do, but where an entry can have only the size of a list.
template <class V, class D, class F>
void each_lost_key(const D& view, F&& take) {
    if constexpr (requires { view.base().delta_is_sampled_rebind(); }) {
        if (view.base().delta_is_sampled_rebind()) {
            for (const auto& key : keys_lost_by_a_switch(view)) {
                take(key.view());
            }
            return;
        }
        if (view.base().schema()->contains_window() && was_vacant_dictionary(view.base())) {
            return;
        }
    }
    if constexpr (detail::can_resize<V>) {
        for (const auto& key : detail::keys_that_lost_a_value(view.base())) {
            take(key.view());
        }
    } else {
        const auto data = view.data_view();
        if (data.structural_delta_current(view.evaluation_time())) {
            const auto removed = data.removed_keys();
            any_slot(removed, [&](std::size_t slot) {
                take(removed.projector(removed.context, removed.memory, slot));
                return false;
            });
        }
    }
}
} // namespace keyed_detail

/// A dictionary's endpoint (END-3, END-7, TYPE-16): its delta is "`updated`,
/// a `dict<K, delta<V>>` of each key added or changed with its delta, and
/// `removed`, a `set<K>`".
template <class K, class V>
struct endpoint_read<hgraph::TSD<K, V>> {
    using value_type = typename keyed_form<V>::type;
    using delta_type = typename keyed_form<hgraph::TSD<K, V>>::delta_type;

    template <class E>
    static delta_type delta(const E& endpoint) {
        const auto& view = detail::viewed(endpoint);
        if constexpr (requires { view.base().delta_is_sampled_rebind(); }) {
            if (view.base().schema()->contains_window()) {
                if (auto source = keyed_detail::restarted_dictionary(view.base())) {
                    using Input = hgraph::In<"source", hgraph::TSD<K, V>>;
                    return updates(Input{std::move(*source)});
                }
            }
        }
        auto change = updates(endpoint);
        // TYPE-16: a key with an update holds a value, and is not removed.
        keyed_detail::each_lost_key<V>(view, [&](const hgraph::ValueView& raw) {
            if (K key = keyed_detail::key_of<K>(raw); !change.updated.contains(key)) {
                change.removed.insert(std::move(key));
            }
        });
        return change;
    }

    /// CTRL-13.5, CTRL-13.6: after a gap only the branch's updates apply.
    template <class E>
    static delta_type updates(const E& endpoint) {
        delta_type change;
        keyed_detail::any_modified_entry(detail::viewed(endpoint), [&](const auto& key, const auto& child) {
            // TYPE-11, CTRL-2: a window can tick with no arrival.
            if (detail::has_update(child)) {
                change.updated.insert_or_assign(keyed_detail::key_of<K>(key), endpoint_read<V>::delta(child));
            }
            return false;
        });
        return change;
    }

    /// The same in a list that the reader was given in this cycle (`mode` is not
    /// `kept`, TIME-10): each key that holds a value has an update, quiet or shared
    /// with the list left as the dictionary may be (CTRL-13.1). A reader that held no
    /// list lost no key (CTRL-13.6).
    template <class E>
    static delta_type delta(const E& endpoint, detail::taking mode) {
        if (mode == detail::taking::kept) {
            return delta(endpoint);
        }
        delta_type change;
        const auto& view = detail::viewed(endpoint);
        for (const auto& [raw, child] : view.items()) {
            detail::count_slot();
            if (auto update = detail::update_taken<V>(child, mode)) {
                change.updated.insert_or_assign(keyed_detail::key_of<K>(raw), std::move(*update));
            }
        }
        if (mode == detail::taking::switched) {
            keyed_detail::each_lost_key<V>(view, [&](const hgraph::ValueView& raw) {
                if (K key = keyed_detail::key_of<K>(raw); !change.updated.contains(key)) {
                    change.removed.insert(std::move(key));
                }
            });
        }
        return change;
    }
    static bool taken_names_change(const delta_type& change) {
        return detail::is_window<V>::value || !change.updated.empty() || !change.removed.empty();
    }

    /// TYPE-16c: whether `delta` has an update or a removal, or a window was sampled.
    template <class E>
    static bool names_change(const E& endpoint) {
        if (keyed_detail::any_modified_entry(detail::viewed(endpoint), [](const auto&, const auto& child) {
                return detail::keeps_update(child);
            })) {
            return true;
        }
        return loses_key(endpoint);
    }

    /// Whether a key lost its value in the cycle (TIME-7, END-5).
    template <class E>
    static bool loses_key(const E& endpoint) {
        bool lost = false;
        keyed_detail::each_lost_key<V>(detail::viewed(endpoint), [&](const hgraph::ValueView&) { lost = true; });
        return lost;
    }

    /// END-7: an empty dictionary is valid, and one with an entry that holds a
    /// value. hgraph calls it valid also where each entry has only a size.
    template <class E>
        requires detail::can_resize<V>
    static bool valid(const E& endpoint) {
        if (!endpoint.valid()) {
            return false;
        }
        const auto& view = detail::viewed(endpoint);
        if constexpr (requires { view.base(); }) {
            return detail::holds_entry_value(view.base().data_view());
        } else {
            // The writes of an evaluation (`KeyedEvaluation`), which has asked its
            // entries already.
            return true;
        }
    }

    /// TIME-7: no key came or went, and each entry that ticks does so for
    /// what left a window in it alone. hgraph calls an entry unmodified that is a
    /// list whose last window lost its value, so where nothing but departures is
    /// found, the keys are asked for such a loss (END-5, TYPE-16).
    template <class E>
    static bool only_departures(const E& endpoint) {
        const auto& view = detail::viewed(endpoint);
        const auto data = view.data_view();
        if (data.structural_delta_current(view.evaluation_time())) {
            const auto added = data.added_keys();
            const auto removed = data.removed_keys();
            if (added.begin() != added.end() || removed.begin() != removed.end()) {
                return false;
            }
        }
        detail::Departures parts;
        if (keyed_detail::any_modified_entry(
                view, [&](const auto&, const auto& child) { return !parts.take(child); })) {
            return false;
        }
        return parts.some() && !loses_key(endpoint);
    }

    /// TIME-9: "`all_valid` is true where every one is, by its own `valid`,
    /// one level deep, an optional child aside ... It is true of a valid
    /// empty collection. `all_valid` of a collection that is not valid is
    /// false."
    template <class E>
    static bool all_valid(const E& endpoint) {
        if constexpr (requires { endpoint.staged_all_valid(); }) {
            return endpoint.staged_all_valid();
        } else {
            if (!fn_valid(endpoint)) {
                return false;
            }
            for (const auto& child : detail::viewed(endpoint).values()) {
                if (!detail::asked_valid(child)) {
                    return false;
                }
            }
            return true;
        }
    }
};

namespace keyed_detail {

/// Whether `S` is a scalar, set or nested dictionary form that `KeyedWrites`
/// models directly (TIME-7).
template <class S>
struct is_staged_keyed_value : std::false_type {};
template <class T>
struct is_staged_keyed_value<hgraph::TS<T>> : std::true_type {};
template <class K>
struct is_staged_keyed_value<hgraph::TSS<K>> : std::true_type {};
template <class K, class V>
struct is_staged_keyed_value<hgraph::TSD<K, V>> : is_staged_keyed_value<V> {};

/// Whether `S` is a set or nested dictionary value form that `KeyedWrites`
/// models directly.
template <class S>
struct is_staged_keyed_collection : std::false_type {};
template <class K>
struct is_staged_keyed_collection<hgraph::TSS<K>> : std::true_type {};
template <class K, class V>
struct is_staged_keyed_collection<hgraph::TSD<K, V>> : is_staged_keyed_value<V> {};

/// Whether `S` is a dictionary whose entries are nested sets or dictionaries
/// modelled by `KeyedWrites`. Whole writes to an already-valid dictionary of
/// this shape compute their net delta so unchanged nested entries stay silent
/// instead of letting hgraph's whole-map touch emit an empty delta (TIME-7).
template <class S>
struct is_nested_keyed_dict : std::false_type {};
template <class K, class V>
struct is_nested_keyed_dict<hgraph::TSD<K, V>> : is_staged_keyed_collection<V> {};

/// TIME-7, TYPE-16: a removal-only delta applied to an unset nested dictionary
/// entry makes that entry valid and empty. hgraph leaves an unset `TSD` invalid
/// on a removal-only delta, so clear ignored removals on unset nested entries.
template <class S>
struct NormalizeUnsetDictRemovals {
    static constexpr bool needed = false;
};

template <class K, class K2, class V2>
struct NormalizeUnsetDictRemovals<hgraph::TSD<K, hgraph::TSD<K2, V2>>> {
    static constexpr bool needed = true;
    using Child = hgraph::TSD<K2, V2>;
    using Delta = typename endpoint_read<hgraph::TSD<K, Child>>::delta_type;

    static void apply(const hgraph::TSDataView& current, Delta& delta) {
        for (auto& [key, child_delta] : delta.updated) {
            const auto child = current.valid() && current.has_current_value()
                                   ? current.as_dict().at(hgraph::Value{key}.view())
                                   : hgraph::TSDataView{};
            const bool child_valid = child.valid() && child.has_current_value();
            if (!child_valid && child_delta.updated.empty() && !child_delta.removed.empty()) {
                child_delta.removed.clear();
            } else if constexpr (NormalizeUnsetDictRemovals<Child>::needed) {
                NormalizeUnsetDictRemovals<Child>::apply(
                    child_valid ? child.borrowed_ref() : hgraph::TSDataView{}, child_delta);
            }
        }
    }
};

/// Whether `S` is a set's form.
template <class S>
struct is_set_form : std::false_type {};
template <class K>
struct is_set_form<hgraph::TSS<K>> : std::true_type {};

/// Whether `S` is the form of a set or of a dictionary.
template <class S>
inline constexpr bool is_keyed_form = is_set_form<S>::value || is_dictionary_form<S>::value;

template <class T, class Held>
bool take_part(const Held& held, const T& wanted);

/// `held`, a value that hgraph stores whole, becomes `wanted`, an equal one.
/// Gives whether the two differed.
template <class T>
bool take_whole(const T& held, const T& wanted) {
    if (detail::identical<T>(held, wanted)) {
        return false;
    }
    // `const_cast`: hgraph finds a key by its `==` and hash, which the value
    // that takes its place has too, so nothing that finds it changes.
    const_cast<T&>(held) = wanted;
    return true;
}

/// The same of the key at `held`, where hgraph stores it: a tuple by its
/// positions, a struct by its fields, an abstract struct as the struct that it
/// is (`detail::bundle_reader`), and any other key that has parts in it whole.
template <class K, class Held>
bool take_key(const Held& held, const K& wanted) {
    if constexpr (!detail::holds_key_parts<K>) {
        return false;
    } else if constexpr (detail::is_tuple<K>::value) {
        const auto positions = held.as_tuple();
        return [&]<std::size_t... I>(std::index_sequence<I...>) {
            // Each of them, so no `||`.
            return (static_cast<int>(take_key(positions.at(I), std::get<I>(wanted))) + ... + 0) != 0;
        }(std::make_index_sequence<std::tuple_size_v<K>>{});
    } else if constexpr (abstract_value<K>) {
        const auto leaf = held.concrete();
        const auto& takers = hgraph::native_value_detail::container<K>::takers();
        const auto taker = takers.find(leaf.schema());
        return taker != takers.end() && taker->second(leaf, wanted);
    } else if constexpr (hgraph::NativeBundleValue<K>) {
        const auto parts = held.as_bundle();
        constexpr auto members = fields<K>::members;
        return [&]<std::size_t... I>(std::index_sequence<I...>) {
            return (static_cast<int>(take_part(parts.at(I), wanted.*std::get<I>(members))) + ... + 0) != 0;
        }(std::make_index_sequence<std::tuple_size_v<std::remove_cvref_t<decltype(members)>>>{});
    } else {
        static_assert(std::is_lvalue_reference_v<decltype(held.template checked_as<K>())>,
                      "a key with parts is read where hgraph stores it");
        return take_whole<K>(held.template checked_as<K>(), wanted);
    }
}

/// Whether hgraph can hold a field of the type `T` as one value of it as well,
/// as it does a window's sample and an `atomic<S?>` (`detail::sample_list`).
template <class T>
inline constexpr bool whole_or_parts =
    detail::is_list<T>::value || detail::is_set<T>::value || detail::is_dict<T>::value;
template <class T>
inline constexpr bool whole_or_parts<std::optional<T>> = !detail::tuple_or_fixed_list<T>;

/// [`take_key`] of the keys in a field of a struct that is a key. hgraph stores
/// a field by its own parts, as `detail::list_member_element` packs it, or whole.
template <class T, class Held>
bool take_part(const Held& held, const T& wanted) {
    if constexpr (detail::holds_key_parts<T> && whole_or_parts<T>) {
        if (held.schema() == hgraph::scalar_descriptor<T>::value_meta()) {
            return take_whole<T>(held.template checked_as<T>(), wanted);
        }
    }
    if constexpr (!detail::holds_key_parts<T>) {
        return false;
    } else if constexpr (std::is_same_v<bundle_value<T>, configured<T>>) {
        return take_whole<T>(held.template checked_as<configured<T>>().held, wanted);
    } else if constexpr (detail::list_member<T>) {
        const auto elements = held.as_list();
        bool differed = false;
        for (std::size_t index = 0; index < wanted.size(); ++index) {
            differed = take_part(elements.at(index), wanted[index]) || differed;
        }
        return differed;
    } else if constexpr (detail::is_tuple<T>::value) {
        const auto positions = held.as_bundle();
        return [&]<std::size_t... I>(std::index_sequence<I...>) {
            return (static_cast<int>(take_part(positions.at(I), std::get<I>(wanted))) + ... + 0) != 0;
        }(std::make_index_sequence<std::tuple_size_v<T>>{});
    } else if constexpr (detail::is_set<T>::value) {
        using K = typename T::key_type;
        bool differed = false;
        for (const auto member : held.as_set()) {
            if (const auto found = wanted.find(key_of<K>(member)); found != wanted.end()) {
                differed = take_key<K>(member, *found) || differed;
            }
        }
        return differed;
    } else if constexpr (detail::is_dict<T>::value) {
        using K = typename T::key_type;
        bool differed = false;
        for (const auto& [key, entry] : held.as_map()) {
            if (const auto found = wanted.find(key_of<K>(key)); found != wanted.end()) {
                differed = take_key<K>(key, found->first) || differed;
                differed = take_part(entry, found->second) || differed;
            }
        }
        return differed;
    } else if constexpr (detail::is_optional<T>::value) {
        const hgraph::OptionalView part = held.as_optional();
        return part.has_value() && wanted.has_value() && take_part(part.value(), *wanted);
    } else {
        return take_key<T>(held, wanted);
    }
}

/// END-5, TYPE-25.5: `key` has just been added to the dictionary or the set
/// `out`. hgraph gives a key that left in the cycle its slot back, with the value
/// that it held then. That is right of a key held before the evaluation, which is
/// no addition to the members of the cycle. Of any other, the value that brings
/// it now is held, also where the key only has such keys in it, as a set of them
/// does (TYPE-1). A dictionary's entry need not have a value yet.
template <class O, class K>
void hold_brought_key(const O& out, const K& key) {
    if constexpr (detail::holds_key_parts<K>) {
        const auto now = out.base().evaluation_time();
        const hgraph::Value wanted{key};
        if constexpr (is_set_form<schema_of<O>>::value) {
            const auto data = out.base().data_view().as_set();
            if (!data.modified(now)) {
                return;
            }
            const auto slot = data.find_slot(wanted.view());
            if (slot < data.slot_capacity() && data.slot_added(slot)) {
                static_cast<void>(take_key<K>(data.at_slot(slot), key));
            }
        } else {
            const auto data = out.base().data_view().as_dict();
            if (!data.structural_delta_current(now)) {
                return;
            }
            const auto slot = data.find_slot(wanted.view());
            if (slot != hgraph::TS_DATA_NO_CHILD_ID && data.membership_slot_added(slot)) {
                static_cast<void>(take_key<K>(data.key_at_slot(slot), key));
            }
        }
    }
}

/// The entries that `written` gives a dictionary, or the members that it gives a
/// set: a collection's own, or those that its delta updates or adds.
template <class Written>
const auto& entries_written(const Written& written) {
    if constexpr (requires { written.updated; }) {
        return written.updated;
    } else if constexpr (requires { written.added; }) {
        return written.added;
    } else {
        return written;
    }
}

/// [`hold_brought_key`] of every key in `written`, at any depth, in the
/// dictionary or the set `out`, which has just been added to the one around it.
template <class O, class Written>
void hold_brought_keys(const O& out, const Written& written) {
    if constexpr (is_set_form<schema_of<O>>::value) {
        for (const auto& key : entries_written(written)) {
            hold_brought_key(out, key);
        }
    } else {
        for (const auto& [key, entry] : entries_written(written)) {
            hold_brought_key(out, key);
            if constexpr (is_keyed_form<typename O::value_schema>) {
                hold_brought_keys(out.at(key), entry);
            }
        }
    }
}

/// What is left to do once hgraph itself has written `written`, a whole value or
/// a delta that outlives the write, to the dictionary or the set `out`:
/// [`hold_brought_key`] of each key that `out` has not now, at any depth. A key
/// that it has stays the one held (TYPE-25.4).
template <class O, class Written>
std::vector<std::function<void(const O&)>> brought_keys(const O& out, const Written& written) {
    std::vector<std::function<void(const O&)>> after;
    if constexpr (!detail::holds_key_parts<Written>) {
        return after;
    } else if constexpr (is_set_form<schema_of<O>>::value) {
        const bool valid = out.valid();
        for (const auto& key : entries_written(written)) {
            const auto* named = std::addressof(key);
            if (!valid || !out.base().data_view().as_set().contains(hgraph::Value{key}.view())) {
                after.push_back([named](const O& now) { hold_brought_key(now, *named); });
            }
        }
    } else {
        constexpr bool nested = is_keyed_form<typename O::value_schema>;
        for (const auto& [key, entry] : entries_written(written)) {
            const auto* named = std::addressof(key);
            const auto* given = std::addressof(entry);
            if (!out.contains(key)) {
                after.push_back([named, given](const O& now) {
                    hold_brought_key(now, *named);
                    if constexpr (nested) {
                        hold_brought_keys(now.at(*named), *given);
                    } else {
                        static_cast<void>(given);
                    }
                });
            } else if constexpr (nested) {
                const auto row = out.at(key);
                if (auto inner = brought_keys(row, entry); !inner.empty()) {
                    after.push_back([named, inner = std::move(inner)](const O& now) {
                        const auto changed = now.at(*named);
                        for (const auto& hold : inner) {
                            hold(changed);
                        }
                    });
                }
            }
        }
    }
    return after;
}

/// TIME-7: hgraph keeps a removed key's child until the cycle ends, and gives
/// the same child back when the key returns. Clear the child of each key that
/// a delta adds, at every depth, so that nothing of the removed entry shows
/// where the delta leaves a part out. `replaced`: the form's delta is its
/// whole value, so there is nothing to clear; `needed`: a delta of the form
/// can add a key whose child must be cleared. An entry published by its parts
/// is cleared whole where it is added (`added_entry`), with any set or
/// dictionary it holds.
template <class S>
struct ClearRestoredEntries {
    static constexpr bool replaced = false;
    static constexpr bool needed = false;
};

template <class T>
struct ClearRestoredEntries<hgraph::TS<T>> {
    static constexpr bool replaced = true;
    static constexpr bool needed = false;
};

template <class K, class V>
struct ClearRestoredEntries<hgraph::TSD<K, V>> {
    static constexpr bool replaced = false;
    static constexpr bool needed = !ClearRestoredEntries<V>::replaced;

    /// False of an empty set or dictionary, which has nothing to clear and
    /// would be named in the parent's delta for it.
    template <class C>
    static bool holds(const C& child) {
        if constexpr (std::is_base_of_v<hgraph::TSDOutputView, C> || std::is_base_of_v<hgraph::TSSOutputView, C>) {
            return !child.empty();
        } else {
            return true;
        }
    }

    template <class O, class Delta>
    static void apply(const O& out, const Delta& delta) {
        for (const auto& [key, change] : delta.updated) {
            const bool held = out.contains(key);
            if (held && !ClearRestoredEntries<V>::needed) {
                continue;
            }
            const auto child = out.at(key);
            if (!held && holds(child)) {
                detail::renewed_child(child);
                detail::invalidated(child);
            }
            if constexpr (ClearRestoredEntries<V>::needed) {
                ClearRestoredEntries<V>::apply(child, change);
            }
        }
    }
};

/// A keyed evaluation visits only keys named by its writes (TIME-7).
struct Membership {
    bool initial;
    bool current;
};

/// END-5, TYPE-25.5: `key` comes to a collection that had it neither before the
/// evaluation nor until now, and is the value held from then on. The entry at
/// `at` is of an equal key that came and went.
template <class Held>
typename Held::iterator brought(Held& held, typename Held::iterator at, const typename Held::key_type& key) {
    auto entry = held.extract(at);
    entry.key() = key;
    return held.insert(std::move(entry)).position;
}

// Defined below, with the direct writes of a dictionary.
template <class O, class R, class U>
void publish_entries(const O& out, bool updates, const R& removed, const U& updated);

/// Whether `entry`, the data of an entry of the form `V` or none, holds a value
/// (END-7): a struct, a tuple or a list does where a part of it does.
template <class V>
bool entry_holds(const hgraph::TSDataView& entry) {
    if constexpr (detail::staged_parts<V>) {
        return detail::holds_entry_value(entry);
    } else {
        return entry.valid() && entry.has_current_value();
    }
}

/// Whether `writes` leave an entry of the form `V`, which has parts, with a value or
/// with the length of a list (TIME-7, TYPE-16). `held` is the entry as the evaluation
/// began, or none.
template <class V>
bool entry_given(const KeyedWrites<V>& writes, const hgraph::TSDataView& held) {
    if (writes.updates()) {
        return true;
    }
    // A part given again what it held is no update, and has a value.
    const StagedPart<detail::DataPart<V>, const KeyedWrites<V>> now{
        &writes, detail::DataPart<V>{detail::same_data(held)}};
    // The length is asked first: it says so with no look at each position.
    return now.keeps_positions() || now.staged_valid();
}

/// Whether the delta `change` gives an entry to a key that a dictionary of entries of
/// the form `V` does not hold. `delta<Quote>()` sets no part and gives none (TIME-7g).
/// It fails as its publication would, for what it names and the type has not
/// (TYPE-16i).
template <class V, class D>
bool gives_entry(const D& change, std::source_location where) {
    if constexpr (!detail::staged_parts<V>) {
        return true;
    } else {
        if (gives_value<V>::of(not_held{}, change)) {
            return true;
        }
        detail::delta_check<V>::of(not_held{}, change, where);
        if constexpr (detail::can_resize<V>) {
            // TYPE-16: a list can be given a length and no value.
            KeyedWrites<V> writes;
            writes.record(hgraph::TSDataView{}, change, where);
            return writes.updates();
        } else {
            return false;
        }
    }
}

/// A scalar publication, including an equal value, stays in the batch.
template <class S>
struct KeyedWrites {
    using Delta = typename endpoint_read<S>::delta_type;

    /// Whether two keys of the form, at any depth, can be equal and differ.
    static constexpr bool keeps_keys = false;

    /// The delta that publishes `value` whole, a nullable's null among them.
    static Delta additions(const typename keyed_form<S>::type& value) {
        return detail::published_value<Delta>(value);
    }

    void record(const hgraph::TSDataView&, const Delta& value,
                std::source_location = std::source_location::current()) {
        latest = value;
    }

    /// A value given whole takes the place of what was written.
    void replace(const hgraph::TSDataView& original, const typename keyed_form<S>::type& value,
                 std::source_location where) {
        record(original, additions(value), where);
    }

    void withdraw(const hgraph::TSDataView&) { latest.reset(); }

    /// Gives hgraph's `out` the net change.
    template <class O>
    void publish_to(const O& out) const {
        hglrt::publish(out, delta());
    }

    bool has_change() const { return latest.has_value(); }

    Delta delta() const { return *latest; }

    /// The value that the last write gives; only where there is one.
    typename keyed_form<S>::type value() const {
        using Value = typename keyed_form<S>::type;
        if constexpr (std::is_same_v<Value, Delta>) {
            return *latest;
        } else {
            // A nullable's delta holds the optional it publishes (TYPE-16g).
            Value given{};
            if (latest->value.has_value()) {
                given = Value(*latest->value);
            }
            return given;
        }
    }

    std::optional<Delta> latest{};
};

template <class K>
struct KeyedWrites<hgraph::TSS<K>> {
    static constexpr bool keeps_keys = detail::holds_key_parts<K>;

    static set_delta<K> additions(const set<K>& value) { return {.added = value}; }

    /// TIME-7: `value`, given whole, supersedes the writes so far. A key that is
    /// there now and in it has not gone, so the value held of it stays (TYPE-25.4).
    void replace(const hgraph::TSDataView& original, const set<K>& value, std::source_location where) {
        if constexpr (keeps_keys) {
            const KeyedWrites before = std::exchange(*this, KeyedWrites{});
            withdraw(original);
            record(original, additions(value), where);
            keep_keys(before);
        } else {
            withdraw(original);
            record(original, additions(value), where);
        }
    }

    template <class O>
    void publish_to(const O& out) const {
        hglrt::publish(out, delta());
    }

    void record(const hgraph::TSDataView& original, const set_delta<K>& delta,
                std::source_location = std::source_location::current()) {
        const auto write = [&](const K& key, bool present) {
            const bool held = original.valid() && original.has_current_value() &&
                              original.as_set().contains(hgraph::Value{key}.view());
            auto [at, noted] = members.try_emplace(key, Membership{held, held});
            if (!noted && present && !at->second.initial && !at->second.current) {
                at = brought(members, at, key);
            }
            auto& member = at->second;
            const bool was = member.initial != member.current;
            member.current = present;
            const bool now = member.initial != member.current;
            if (was != now) {
                if (now) {
                    ++active_changes;
                } else {
                    --active_changes;
                }
            }
        };
        for (const auto& key : delta.removed) {
            write(key, false);
        }
        for (const auto& key : delta.added) {
            write(key, true);
        }
    }

    void withdraw(const hgraph::TSDataView& original) {
        members.clear();
        active_changes = 0;
        if (original.valid() && original.has_current_value()) {
            for (const auto& raw : original.as_set().values()) {
                if (members.try_emplace(key_of<K>(raw), Membership{true, false}).second) {
                    ++active_changes;
                }
            }
        }
    }

    /// `replace`: each member that `before` had and that is here still
    /// keeps the value held.
    void keep_keys(const KeyedWrites& before) {
        for (const auto& [key, member] : before.members) {
            if (member.initial || !member.current) {
                continue;
            }
            if (const auto at = members.find(key); at != members.end() && at->second.current) {
                brought(members, at, key);
            }
        }
    }

    bool has_change() const { return active_changes > 0; }

    /// Make `held`, the members as the evaluation began, those of now.
    void apply(set<K>& held) const {
        for (const auto& [key, member] : members) {
            if (member.current) {
                held.insert(key);
            } else {
                held.erase(key);
            }
        }
    }

    set_delta<K> delta() const {
        set_delta<K> result;
        for (const auto& [key, member] : members) {
            if (!member.initial && member.current) {
                result.added.insert(key);
            } else if (member.initial && !member.current) {
                result.removed.insert(key);
            }
        }
        return result;
    }

    dict<K, Membership> members{};
    std::size_t active_changes{};
};

template <class K, class V>
struct KeyedWrites<hgraph::TSD<K, V>> {
    using Value = typename keyed_form<V>::type;
    using Delta = typename endpoint_read<hgraph::TSD<K, V>>::delta_type;
    static constexpr bool keeps_keys = detail::holds_key_parts<K> || KeyedWrites<V>::keeps_keys;

    static Delta additions(const dict<K, Value>& value) {
        Delta result;
        for (const auto& [key, child] : value) {
            result.updated.emplace(key, KeyedWrites<V>::additions(child));
        }
        return result;
    }

    struct Entry {
        Membership member;
        bool valid;
        bool withdrawn{};
        bool active{};
        KeyedWrites<V> child{};
    };

    static bool entry_active(const Entry& entry) {
        if (!entry.member.current) {
            return entry.member.initial;
        }
        return !entry.member.initial || !entry.valid || entry.child.has_change();
    }

    void update_active(Entry& entry) {
        const bool now = entry_active(entry);
        if (entry.active != now) {
            entry.active = now;
            if (now) {
                ++active_changes;
            } else {
                --active_changes;
            }
        }
    }

    void withdraw(const hgraph::TSDataView& original) {
        entries.clear();
        active_changes = 0;
        base_all_valid_.reset();
        if (original.valid() && original.has_current_value()) {
            for (const auto& [raw_key, child] : original.as_dict().items()) {
                const bool valid = entry_holds<V>(child);
                auto [it, inserted] =
                    entries.try_emplace(key_of<K>(raw_key), Entry{{true, false}, valid, true});
                if (inserted) {
                    update_active(it->second);
                }
            }
        }
    }

    /// The entry of `key` as the evaluation began.
    static hgraph::TSDataView initial(const hgraph::TSDataView& original, const K& key) {
        return original.valid() ? original.as_dict().at(hgraph::Value{key}.view()) : hgraph::TSDataView{};
    }

    /// What is recorded of `key`, whose entry was `source` as the evaluation
    /// began. `brings`: a write that adds the key where there is none.
    typename dict<K, Entry>::iterator entry_for(const K& key, const hgraph::TSDataView& source, bool brings) {
        const bool held = source.valid();
        auto [at, noted] = entries.try_emplace(key, Entry{{held, held}, held && entry_holds<V>(source)});
        if (!noted && brings && !at->second.member.initial && !at->second.member.current) {
            at = brought(entries, at, key);
        }
        return at;
    }

    /// Write the entry of `key`, added where there is none: `change` is given
    /// the writes of the entry and what it held as the evaluation began.
    template <class F>
    void edit(const hgraph::TSDataView& original, const K& key, F&& change) {
        const auto source = initial(original, key);
        auto& entry = entry_for(key, source, true)->second;
        // TYPE-16: an entry with no value can have the length of a list.
        const auto child_source = source.valid() && (detail::can_resize<V> || source.has_current_value())
                                      ? source.borrowed_ref()
                                      : hgraph::TSDataView{};
        [[maybe_unused]] const bool present = entry.member.current;
        if (entry.withdrawn) {
            entry.child.withdraw(child_source);
            entry.withdrawn = false;
        }
        entry.member.current = true;
        change(entry.child, child_source);
        if constexpr (detail::staged_parts<V>) {
            // TIME-7g: a write that sets no part, `delta<Quote>()`, adds no key.
            if (!present && !entry_given<V>(entry.child, child_source)) {
                entry.member.current = false;
                entry.withdrawn = entry.member.initial;
                entry.child = KeyedWrites<V>{};
            }
        }
        update_active(entry);
    }

    /// A dictionary given whole: each entry it gives is whole too, and a key that
    /// it leaves out is removed. A key that is there now and in it stays the one
    /// held, as of a set.
    void replace(const hgraph::TSDataView& original, const dict<K, Value>& value, std::source_location where) {
        const auto give = [&] {
            withdraw(original);
            for (const auto& [key, given] : value) {
                edit(original, key, [&given, where](KeyedWrites<V>& child, const hgraph::TSDataView& held) {
                    child.replace(held, given, where);
                });
            }
        };
        if constexpr (keeps_keys) {
            const KeyedWrites before = std::exchange(*this, KeyedWrites{});
            give();
            keep_keys(before);
        } else {
            give();
        }
    }

    void record(const hgraph::TSDataView& original, const Delta& delta,
                std::source_location where = std::source_location::current()) {
        for (const auto& key : delta.removed) {
            auto& entry = entry_for(key, initial(original, key), false)->second;
            entry.member.current = false;
            entry.withdrawn = entry.member.initial;
            entry.child = KeyedWrites<V>{};
            update_active(entry);
        }
        for (const auto& [key, value] : delta.updated) {
            edit(original, key, [&value, where](KeyedWrites<V>& child, const hgraph::TSDataView& held) {
                child.record(held, value, where);
            });
        }
    }

    /// `replace`: each key that `before` had and that is here still keeps
    /// the value held, and so do the keys inside its entry.
    void keep_keys(const KeyedWrites& before) {
        for (const auto& [key, entry] : before.entries) {
            auto at = entries.find(key);
            if (!entry.member.current || at == entries.end() || !at->second.member.current) {
                continue;
            }
            if constexpr (detail::holds_key_parts<K>) {
                if (!entry.member.initial) {
                    at = brought(entries, at, key);
                }
            }
            if constexpr (KeyedWrites<V>::keeps_keys) {
                at->second.child.keep_keys(entry.child);
            }
        }
    }

    /// Gives hgraph's `out` the net change: each key that left, then each entry's
    /// own. An entry with parts is given each of them once (part_writes.h), so a
    /// key removed and set again with fewer fields is one update, whose delta has
    /// the fields that it lost in `removed` (TYPE-16i).
    template <class O>
    void publish_to(const O& out) const {
        if constexpr (!detail::parts_within<V>) {
            hglrt::publish(out, delta());
        } else {
            const auto each = [this](bool current, const auto& act) {
                for (const auto& [key, entry] : entries) {
                    if (entry.active && entry.member.current == current) {
                        act(key, entry);
                    }
                }
            };
            bool updates = false;
            each(true, [&updates](const K&, const Entry&) { updates = true; });
            publish_entries(
                out, updates,
                [&each](const auto& take) { each(false, [&take](const K& key, const Entry&) { take(key); }); },
                [&each](const auto& give) {
                    each(true, [&give](const K& key, const Entry& entry) {
                        give(key, [&entry](const auto& place) { entry.child.publish_to(place); });
                    });
                });
        }
    }

    bool has_change() const { return active_changes > 0; }

    /// Make `held`, the entries with a value as the evaluation began, those of
    /// now.
    void apply(dict<K, Value>& held) const {
        for (const auto& [key, entry] : entries) {
            if (!entry.member.current) {
                held.erase(key);
            } else if (entry.active) {
                if constexpr (is_staged_keyed_collection<V>::value) {
                    entry.child.apply(held.try_emplace(key).first->second);
                } else {
                    held.insert_or_assign(key, entry.child.value());
                }
            }
        }
    }

    Delta delta() const {
        Delta result;
        for (const auto& [key, entry] : entries) {
            if (!entry.active) {
                continue;
            }
            if (!entry.member.current) {
                result.removed.insert(key);
            } else {
                result.updated.insert_or_assign(key, entry.child.delta());
            }
        }
        return result;
    }

    template <class O>
    bool all_valid(const O& output, bool wrote) const {
        if (!wrote && !output.valid()) {
            return false;
        }
        if constexpr (detail::parts_within<V>) {
            // A write can leave an entry with no value.
            return every_entry_valid(*this, output);
        }
        if (!output.valid() || base_all_valid_.value_or(false)) {
            return true;
        }
        bool initial_valid = true;
        bool current_valid = true;
        for (const auto& [key, child] : output.items()) {
            if (!detail::asked_valid(child)) {
                initial_valid = false;
                if (!entries.contains(key_of<K>(key))) {
                    current_valid = false;
                    break;
                }
            }
        }
        if (initial_valid) {
            base_all_valid_ = true;
        }
        return current_valid;
    }

    dict<K, Entry> entries{};
    std::size_t active_changes{};
    mutable std::optional<bool> base_all_valid_{};
};

/// Tick the dictionary `out` without a change to an entry: a publication that
/// makes one with no value valid and empty (TIME-7).
template <class O>
void touch_dictionary(const O& out) {
    out.base().as_dict().begin_mutation(out.evaluation_time()).touch();
}

/// The entry of `key` in the dictionary output `out`, added where `out` does
/// not hold the key. One added is a new entry: nothing shows of an entry of the
/// same key that the cycle removed (`ClearRestoredEntries`).
template <class O>
auto added_entry(const O& out, const typename O::key_type& key) {
    const bool held = out.contains(key);
    auto child = out.at(key);
    if (!held) {
        hold_brought_key(out, key);
    }
    if (!held && ClearRestoredEntries<schema_of<O>>::holds(child)) {
        // What `invalidate` leaves in an entry that is not valid.
        detail::renewed_child(child);
        // What `renewed_child` leaves: an entry that is an empty list.
        detail::invalidated(child);
    }
    return child;
}

/// Before a write to the dictionary `out`: keep whether it held a value, where
/// an entry can come with only the size of a list (TIME-3, TIME-7, END-7).
template <class O>
void remember_validity(const O& out) {
    if constexpr (detail::can_resize<schema_of<O>>) {
        detail::remember_dictionary_value(out.base());
    }
}

/// Publish a change to a dictionary whose entries publish by their parts
/// (TIME-7, TYPE-16). `removed` gives what it is called with each key that leaves,
/// and `updated` each key that is written and what writes its entry. `updates`:
/// there is one of these.
template <class O, class R, class U>
void publish_entries(const O& out, bool updates, const R& removed, const U& updated) {
    remember_validity(out);
    removed([&out](const auto& key) {
        // HGL ignores a removal that names a key the dictionary does not hold.
        detail::withdraw_leaving_key(out.base(), hgraph::Value{key}.view());
        static_cast<void>(out.erase(key));
    });
    if (!updates && !out.valid()) {
        touch_dictionary(out);
    }
    updated([&out](const auto& key, const auto& write) { write(added_entry(out, key)); });
}

/// Publish `delta` to a dictionary whose entries publish by their parts
/// (`published_by_parts`): each removal, then each entry's own delta through
/// its form's publisher (TIME-7, TYPE-16). A delta that sets no part adds no key, and
/// a dictionary left with no value is then valid and empty (TIME-7g).
template <class O>
void publish_entries(const O& out, const endpoint_delta_t<O>& delta, std::source_location where) {
    bool left_out = false;
    publish_entries(
        out, !delta.updated.empty(),
        [&delta](const auto& take) {
            for (const auto& key : delta.removed) {
                take(key);
            }
        },
        [&out, &delta, &left_out, where](const auto& give) {
            for (const auto& [key, entry] : delta.updated) {
                const auto& change = entry;
                if (!out.contains(key) && !gives_entry<typename O::value_schema>(change, where)) {
                    left_out = true;
                    continue;
                }
                give(key, [&change, where](const auto& place) {
                    publisher<typename O::value_schema>::change(place, change, where);
                });
            }
        });
    if (left_out && !out.valid()) {
        touch_dictionary(out);
    }
}

/// Publish `value` whole to such a dictionary: each entry it gives, the same
/// value again included, and the removal of each key it leaves out (TIME-7).
template <class O>
void publish_entries(const O& out, const typename keyed_form<schema_of<O>>::type& value,
                     std::source_location where) {
    using K = typename O::key_type;
    remember_validity(out);
    if (value.empty() && !out.valid()) {
        touch_dictionary(out);
    }
    std::vector<K> left_out;
    for (const auto& [raw, child] : out.items()) {
        static_cast<void>(child);
        if (K key = key_of<K>(raw); !value.contains(key)) {
            left_out.push_back(std::move(key));
        }
    }
    for (const auto& [key, entry] : value) {
        publisher<typename O::value_schema>::whole(added_entry(out, key), entry, where);
    }
    for (const auto& key : left_out) {
        detail::withdraw_leaving_key(out.base(), hgraph::Value{key}.view());
        static_cast<void>(out.erase(key));
    }
}

} // namespace keyed_detail

namespace keyed_detail {
/// END-4, END-10, TIME-10: clear the entries that a delta is about to remove,
/// at any depth of dictionaries (`detail::withdraw_leaving`).
template <class S>
struct LeavingEntries {
    template <class D>
    static void withdraw(const hgraph::TSOutputView&, const D&) {}
};

template <class K, class V>
struct LeavingEntries<hgraph::TSD<K, V>> {
    using Delta = typename endpoint_read<hgraph::TSD<K, V>>::delta_type;

    static void withdraw(const hgraph::TSOutputView& out, const Delta& delta) {
        for (const auto& key : delta.removed) {
            if (!delta.updated.contains(key)) {
                detail::withdraw_leaving_key(out, hgraph::Value{key}.view());
            }
        }
        if constexpr (detail::is_dict<typename keyed_form<V>::type>::value) {
            const auto entries = out.as_dict();
            for (const auto& [key, child] : delta.updated) {
                const hgraph::Value held{key};
                if (entries.contains(held.view())) {
                    LeavingEntries<V>::withdraw(entries.at(held.view()), child);
                }
            }
        }
    }
};

/// The same of a dictionary that is about to be published whole as `value`.
template <class T>
void withdraw_left_out(const hgraph::TSOutputView& out, const T& value) {
    const auto entries = out.as_dict();
    for (const auto key : entries.keys()) {
        if (!value.contains(key_of<typename T::key_type>(key))) {
            detail::withdraw_leaving(entries.at(key));
        }
    }
}
} // namespace keyed_detail

/// `out[key]` as the place that an assignment writes, or that holds the one it
/// writes (TIME-7, GEN-20): the entry, added where the dictionary has not the
/// key (EXPR-3). An unstable key fails before `out` changes (TYPE-25.3). For a delta,
/// `entry_takes` says first whether there is a write.
template <class O>
auto out_entry(const O& out, const typename O::key_type& key) {
    detail::check_selected_key(key);
    keyed_detail::remember_validity(out);
    return keyed_detail::added_entry(out, key);
}

namespace keyed_detail {

/// `return delta`, `out = delta` (TIME-7): a `delta<T>`, "published as that
/// change", through hgraph's write of a delta, or through each entry's own
/// publisher where the entries publish by their parts.
template <class E>
void write_keyed(const E& out, const endpoint_delta_t<E>& delta,
                 std::source_location where = std::source_location::current()) {
    using Schema = schema_of<E>;
    using Form = keyed_form<Schema>;
    if constexpr (keyed_detail::published_by_parts<Schema>::value) {
        keyed_detail::publish_entries(out, delta, where);
        return;
    } else if constexpr (detail::is_dict<typename Form::type>::value) {
        const auto brought = keyed_detail::brought_keys(out, delta);
        const auto apply = [&](const auto& change) {
            hgraph::apply_delta(out.base(), Form::change(change).view());
            for (const auto& hold : brought) {
                hold(out);
            }
        };
        keyed_detail::LeavingEntries<Schema>::withdraw(out.base(), delta);
        // TIME-7, TYPE-16: ignored removals name no change, but make an
        // unset dictionary valid and empty. hgraph's removal-only delta
        // leaves it unset; its whole empty publication establishes validity.
        if (!out.valid() && delta.updated.empty() && !delta.removed.empty()) {
            hgraph::apply_current_value(out.base(), Form::whole(typename Form::type{}).view());
            return;
        }
        if constexpr (keyed_detail::ClearRestoredEntries<Schema>::needed) {
            keyed_detail::ClearRestoredEntries<Schema>::apply(out, delta);
        }
        if constexpr (keyed_detail::NormalizeUnsetDictRemovals<Schema>::needed) {
            auto normalized = delta;
            const auto base = out.valid() ? out.base().data_view().borrowed_ref() : hgraph::TSDataView{};
            keyed_detail::NormalizeUnsetDictRemovals<Schema>::apply(base, normalized);
            apply(normalized);
        } else {
            apply(delta);
        }
    } else {
        const auto brought = keyed_detail::brought_keys(out, delta);
        hgraph::apply_delta(out.base(), Form::change(delta).view());
        for (const auto& hold : brought) {
            hold(out);
        }
    }
}

/// `return value`, `out = value` of a set's or a dictionary's result
/// (TIME-7): a value given whole, "published as its change from what the
/// result holds", through hgraph's whole write. For an already-valid
/// dictionary of sets or nested dictionaries, compute the net change so
/// unchanged nested entries do not emit an empty tick. Entries that publish by
/// their parts are published each through its own publisher.
template <class E>
void write_keyed(const E& out, const typename keyed_form<schema_of<E>>::type& value,
                 std::source_location where = std::source_location::current()) {
    using Schema = schema_of<E>;
    if constexpr (keyed_detail::published_by_parts<Schema>::value) {
        keyed_detail::publish_entries(out, value, where);
        return;
    } else if constexpr (keyed_detail::is_nested_keyed_dict<Schema>::value) {
        if (out.valid()) {
            keyed_detail::KeyedWrites<Schema> writes;
            const auto base = out.base().data_view().borrowed_ref();
            writes.withdraw(base);
            writes.record(base, keyed_detail::KeyedWrites<Schema>::additions(value));
            if (writes.has_change()) {
                write_keyed(out, writes.delta());
            }
            return;
        }
    }
    if constexpr (!keyed_detail::published_by_parts<Schema>::value) {
        const auto brought = keyed_detail::brought_keys(out, value);
        if constexpr (detail::is_dict<typename keyed_form<Schema>::type>::value) {
            keyed_detail::withdraw_left_out(out.base(), value);
        }
        hgraph::apply_current_value(out.base(), keyed_form<Schema>::whole(value).view());
        for (const auto& hold : brought) {
            hold(out);
        }
    }
}

/// The form of an entry of a dictionary of the form `S`.
template <class S>
struct entry_form;
template <class K, class V>
struct entry_form<hgraph::TSD<K, V>> {
    using type = V;
};

/// The writes by key of a dictionary that is a place of its own, or a part of a
/// result: `gone` where that part was cleared, and not written since.
template <class S>
const KeyedWrites<S>* writes_by_key(const KeyedWrites<S>* writes, bool&) {
    return writes;
}
template <class S>
const KeyedWrites<S>* writes_by_key(const detail::LeafWrites<S>* writes, bool& gone) {
    using Action = detail::PartState::Action;
    if (writes == nullptr || writes->state.action == Action::None) {
        return nullptr;
    }
    gone = writes->state.action == Action::Cleared;
    return gone ? nullptr : &writes->writes;
}

/// Gives `look` what is written of the entry of `key`, or null, its data as the
/// evaluation began, and whether that is gone: `writes`, `held` and `gone` say the
/// same of the dictionary of the form `S`.
template <class S, class W, class K, class F>
void peek_entry(const W* writes, const hgraph::TSDataView& held, bool gone, const K& key, F&& look) {
    using V = typename entry_form<S>::type;
    const KeyedWrites<V>* child = nullptr;
    if (const auto* keys = writes_by_key(writes, gone)) {
        if (const auto found = keys->entries.find(key); found != keys->entries.end()) {
            gone = !found->second.member.current;
            child = gone ? nullptr : &found->second.child;
        }
    }
    look(child, KeyedWrites<S>::initial(held, key), gone);
}

/// `out[key]`, or an entry of one, in an evaluation that holds its writes
/// (`KeyedEvaluation`): the place that an assignment writes (TIME-7, GEN-20).
/// `S` is the form of the entry, and `Parent` a pointer to the evaluation or
/// the place that the entry is in. Making one writes nothing: the key is added
/// by the write.
template <class S, class Parent>
class KeyedPlace : public detail::PlaceParts<KeyedPlace<S, Parent>, S> {
  public:
    using schema = S;

    /// How `publish` writes to a place: into the evaluation, not to hgraph.
    struct staged_publisher {
        /// A value given whole replaces what the entry holds.
        static void whole(const KeyedPlace& out, const typename keyed_form<S>::type& value,
                          std::source_location where) {
            out.edit([&value, where](KeyedWrites<S>& writes, const hgraph::TSDataView& held) {
                writes.replace(held, value, where);
            }, where);
        }

        /// A delta adds to what the entry holds.
        static void change(const KeyedPlace& out, const typename endpoint_read<S>::delta_type& delta,
                           std::source_location where) {
            out.edit([&delta, where](KeyedWrites<S>& writes, const hgraph::TSDataView& held) {
                writes.record(held, delta, where);
            }, where);
        }

        /// TYPE-11: a V written to a window, where its delta is another type.
        template <class V>
            requires detail::is_window<S>::value
        static void arrival(const KeyedPlace& out, const V& value) {
            using Given = typename S::value_type;
            change(out, detail::window_arrival<Given>::of(value), std::source_location::current());
        }
    };

    using key_t = typename keyed_form<typename std::remove_pointer_t<Parent>::schema>::type::key_type;

    KeyedPlace(Parent parent, key_t key) : parent_(std::move(parent)), key_(std::move(key)) {}

    /// Give `change` the writes of this entry, and what it held as the
    /// evaluation began.
    template <class F>
    void edit(F&& change, std::source_location where) const {
        const auto within = [&](auto& writes, const hgraph::TSDataView& held) {
            writes.edit(held, key_, change);
        };
        if constexpr (std::is_pointer_v<Parent>) {
            parent_->edit(within, where);
        } else {
            parent_.edit(within, where);
        }
    }

    /// Give `look` what the writes so far are of this entry, as `StagedPart::peek`
    /// does. The key is not added.
    template <class F>
    void peek(F&& look) const {
        using Outer = typename std::remove_pointer_t<Parent>::schema;
        const auto within = [&](const auto* writes, const hgraph::TSDataView& held, bool gone) {
            peek_entry<Outer>(writes, held, gone, key_, look);
        };
        if constexpr (std::is_pointer_v<Parent>) {
            parent_->peek(within);
        } else {
            parent_.peek(within);
        }
    }

  private:
    Parent parent_;
    key_t key_;
};

} // namespace keyed_detail

/// The one write of a keyed result that its evaluation can write more than
/// once (TIME-7, END-5): hold the changes until the handlers end, then publish
/// the net one. What the evaluation holds follows the keys written, not the
/// number of writes. An `invalidate(out)` is held too. Within the evaluation
/// `valid`, `all_valid` and a read of the whole or of an entry (`keyed_child`)
/// see what the actions so far have made. Its delta exists only once the
/// evaluation has ended (TIME-9).
template <class O>
class KeyedEvaluation {
  public:
    using schema = schema_of<O>;
    using Value = typename keyed_form<schema>::type;
    using Delta = endpoint_delta_t<O>;

    explicit KeyedEvaluation(const O& output) : output_(output) {}

    /// Whether `out` is valid after the actions so far.
    bool valid() const {
        if constexpr (detail::is_dict<Value>::value && detail::can_resize<schema>) {
            // END-7: an entry can have the length of a list and no value.
            if (wrote_) {
                return dictionary_holds(writes(), detail::data_of(output_));
            }
        }
        return wrote_ || (!cleared_ && fn_valid(output_));
    }

    /// TIME-9: one-level validity of a staged dictionary evaluation.
    bool staged_all_valid() const
        requires requires(const keyed_detail::KeyedWrites<schema>& writes, const O& output) {
            writes.all_valid(output, true);
        }
    {
        return !cleared_ && (whole_.has_value() || staged_.all_valid(output_, wrote_));
    }

    /// TIME-1, TIME-7: `out` read whole, the value as the evaluation began with
    /// the writes so far over it. Nothing where it is not valid.
    std::optional<Value> staged_whole() const {
        if constexpr (keyed_detail::KeyedWrites<schema>::keeps_keys) {
            // The keys held can be others than those of the value written.
            materialize_whole();
        } else if (whole_) {
            return whole_;
        }
        if (!valid()) {
            return std::nullopt;
        }
        return wrote_ ? detail::whole_after(staged_, output_) : whole<schema>::read(output_);
    }

    /// The output as the evaluation began, which the writes so far are over.
    const O& original_output() const { return output_; }

    /// Whether `invalidate(out)` has dropped what the output holds.
    bool cleared() const { return cleared_; }

    /// The writes so far, by key.
    const keyed_detail::KeyedWrites<schema>& writes() const {
        materialize_whole();
        return staged_;
    }

    /// `out[key]` as the place that an assignment writes (TIME-7, GEN-20).
    auto entry(typename Value::key_type key)
        requires detail::is_dict<Value>::value
    {
        using Entry = typename keyed_detail::entry_form<schema>::type;
        return keyed_detail::KeyedPlace<Entry, KeyedEvaluation*>{this, std::move(key)};
    }

    /// Give `change` the writes so far and what the output held as the
    /// evaluation began: a write of an entry of a dictionary, which makes the
    /// dictionary valid. An assignment that writes nothing does not come here
    /// (`entry_takes`).
    template <class F>
    void edit(F&& change, std::source_location where) {
        invalidation_.designate(where);
        materialize_whole();
        wrote_ = true;
        change(staged_, original());
    }

    /// Give `look` the writes so far, what the output held as the evaluation began,
    /// and whether that is gone.
    template <class F>
    void peek(F&& look) const {
        look(&writes(), original(), cleared_);
    }

    /// END-4: drop what is staged and what the output held. hgraph is told once,
    /// when the handlers have ended (END-5). No write follows in this evaluation
    /// (TIME-7).
    void invalidate() {
        staged_ = {};
        whole_.reset();
        wrote_ = false;
        cleared_ = true;
        invalidation_.mark();
    }

    /// TIME-7: a whole write supersedes every earlier write. Leave it whole
    /// until an observation, later delta or commit computes the net change.
    void write(Value value, std::source_location where = std::source_location::current()) {
        invalidation_.admit(output_, value, where);
        if constexpr (keyed_detail::KeyedWrites<schema>::keeps_keys) {
            // The keys of an earlier one that this one has too stay as they are.
            materialize_whole();
        }
        whole_.emplace(std::move(value));
        wrote_ = true;
    }

    /// Record a delta against the sparse state of touched keys, in source order.
    void write(const Delta& delta, std::source_location where = std::source_location::current()) {
        invalidation_.admit(output_, delta, where);
        materialize_whole();
        // ERR-8: a write that fails leaves those before it as they were.
        if constexpr (detail::can_resize<schema>) {
            using Writes = keyed_detail::KeyedWrites<schema>;
            detail::delta_check<schema>::of(
                StagedPart<detail::DataPart<schema>, const Writes>{&staged_, detail::DataPart<schema>{original()}},
                delta, where);
        } else {
            detail::delta_check<schema>::of(not_held{}, delta, where);
        }
        wrote_ = true;
        staged_.record(original(), delta, where);
    }

    /// Ordinary early returns leave the lambda and commit at the same boundary.
    template <class F>
    void run(F&& handlers) {
        detail::run_and_commit(*this, handlers, [this] { commit(); });
    }

  private:
    hgraph::TSDataView original() const {
        return output_.valid() ? output_.base().data_view().borrowed_ref() : hgraph::TSDataView{};
    }

    void materialize_whole() const {
        if (whole_) {
            // Replace from the value at entry, discarding any prior staged delta.
            // Unmentioned keys stay withdrawn. Nested keyed values do the same.
            staged_.replace(original(), *whole_, std::source_location::current());
            whole_.reset();
        }
    }

    bool staged_tick() const {
        materialize_whole();
        return wrote_ && (staged_.has_change() || !output_.valid());
    }

    void commit() {
        if (cleared_) {
            fn_invalidate(output_);
        } else if (staged_tick()) {
            staged_.publish_to(output_);
        }
    }

    const O& output_;
    mutable keyed_detail::KeyedWrites<schema> staged_{};
    mutable std::optional<Value> whole_{};
    bool wrote_{};
    /// `invalidate(out)` has run, and the output still holds what it held.
    bool cleared_{};
    Invalidation invalidation_{};
};

/// END-4: clear a keyed output within its evaluation.
template <class O>
void fn_invalidate(KeyedEvaluation<O>& out) {
    out.invalidate();
}

/// `out[key]` as a place that an assignment writes, within an evaluation that
/// holds its writes (TIME-7, GEN-20).
template <class O>
auto out_entry(KeyedEvaluation<O>& out, const typename KeyedEvaluation<O>::Value::key_type& key) {
    detail::check_selected_key(key);
    return out.entry(key);
}

/// The same of an entry below another, `out[outer][key]`.
template <class S, class Parent>
auto out_entry(const keyed_detail::KeyedPlace<S, Parent>& place,
               const typename keyed_form<S>::type::key_type& key) {
    using Entry = typename keyed_detail::entry_form<S>::type;
    using Outer = keyed_detail::KeyedPlace<S, Parent>;
    detail::check_selected_key(key);
    return keyed_detail::KeyedPlace<Entry, Outer>{place, key};
}

/// The same of an entry of a dictionary that is a part of a result or of an entry,
/// `out.book[key]`, `out[outer].book[key]` (part_writes.h).
template <class E, class W>
    requires(!std::is_const_v<W>)
auto out_entry(const StagedPart<E, W>& place, const typename keyed_form<schema_of<E>>::type::key_type& key) {
    using Entry = typename keyed_detail::entry_form<schema_of<E>>::type;
    using Outer = decltype(place.writer());
    detail::check_selected_key(key);
    return keyed_detail::KeyedPlace<Entry, Outer>{place.writer(), key};
}
template <class S, class Parent, class Step>
auto out_entry(const detail::EntryPart<S, Parent, Step>& place,
               const typename keyed_form<S>::type::key_type& key) {
    using Entry = typename keyed_detail::entry_form<S>::type;
    using Outer = detail::EntryPart<S, Parent, Step>;
    detail::check_selected_key(key);
    return keyed_detail::KeyedPlace<Entry, Outer>{place, key};
}

namespace keyed_detail {

/// Publish a keyed delta within an evaluation.
template <class O>
void write_keyed(KeyedEvaluation<O>& out, const typename KeyedEvaluation<O>::Delta& delta,
                 std::source_location where = std::source_location::current()) {
    out.write(delta, where);
}

/// A whole keyed publication replaces what the evaluation currently holds.
template <class O>
void write_keyed(KeyedEvaluation<O>& out, typename KeyedEvaluation<O>::Value value,
                 std::source_location where = std::source_location::current()) {
    out.write(std::move(value), where);
}

/// Reuse keyed publication wherever a generic publisher holds this form.
template <class Schema>
struct KeyedPublisher {
    template <class O>
    static void whole(O&& out, const schema_value_t<Schema>& value, std::source_location where) {
        write_keyed(out, value, where);
    }

    template <class O>
    static void change(O&& out, const typename endpoint_read<Schema>::delta_type& value,
                       std::source_location where) {
        write_keyed(out, value, where);
    }
};
} // namespace keyed_detail

/// FN-3: a constant set publishes whole through its membership port.
template <class K>
struct publisher<hgraph::TSS<K>> : keyed_detail::KeyedPublisher<hgraph::TSS<K>> {};

namespace detail {
/// A dictionary's delta fails for what the delta of an entry names.
template <class K, class V>
struct delta_check<hgraph::TSD<K, V>> {
    template <class E, class D>
    static void of(const E& at, const D& delta, std::source_location where) {
        if constexpr (parts_within<V>) {
            for (const auto& [key, entry] : delta.updated) {
                if constexpr (!std::is_same_v<E, not_held> && can_resize<V>) {
                    // An entry that the delta removes too is a new one.
                    if (!delta.removed.contains(key)) {
                        const auto& name = key;
                        const auto& change = entry;
                        at.peek([&](const auto* writes, const hgraph::TSDataView& held, bool gone) {
                            keyed_detail::peek_entry<hgraph::TSD<K, V>>(
                                writes, held, gone, name,
                                [&](const auto* child, const hgraph::TSDataView& began, bool taken) {
                                    using W = std::remove_pointer_t<decltype(child)>;
                                    delta_check<V>::of(
                                        StagedPart<DataPart<V>, W>{child, DataPart<V>{same_data(began)}, false, taken},
                                        change, where);
                                });
                        });
                        continue;
                    }
                }
                delta_check<V>::of(not_held{}, entry, where);
            }
        }
    }
};
} // namespace detail

/// FN-3: a constant dictionary publishes whole through its keyed port.
template <class K, class V>
struct publisher<hgraph::TSD<K, V>> : keyed_detail::KeyedPublisher<hgraph::TSD<K, V>> {};

namespace keyed_detail {
// An explicit lifecycle key can outlive a split entry. A compiled child
// that gives its boundary port needs a node to publish that withdrawal.
template <class V>
struct MapChildForward {
    static void eval(hgraph::In<"source", V, hgraph::InputValidity::Unchecked> source,
                     hgraph::Out<V> out) {
        const auto& output = [&]() -> const hgraph::TSOutputView& {
            if constexpr (std::is_base_of_v<hgraph::TSOutputView, hgraph::Out<V>>) {
                return out;
            } else {
                return out.base();
            }
        }();
        forward_map_entry(output, source.base());
    }
};

/// MAP-10, TYPE-11: copy the first publication of a child into a fresh
/// entry, preserving the distinction between window samples and arrivals.
void publish_map_entry(const hgraph::TSOutputView& target, const hgraph::TSInputView& source);

/// MAP-7, MAP-10, SET-1: bring the published dictionary `target` in step with
/// the live `children`. A key is there while its child is, and the dictionary
/// is valid while it is empty or some child has a value (TIME-9).
/// `silent_rows` is what the last call gave: whether a child that is itself a
/// dictionary may have keys and no value.
[[nodiscard]] bool publish_map_entries(const hgraph::TSOutputView& target, const hgraph::TSInputView& children,
                                       bool silent_rows);

/// Observe the live children of a keyed map through a dictionary of publications.
template <class K, class V>
struct PublishedMapEntries {
    using Schema = hgraph::TSD<K, V>;
    static constexpr auto name = published_map_entries_name;

    static void start(hgraph::Out<Schema> out) { drop_left_keys(out.base()); }

    static void eval(hgraph::In<"children", Schema, hgraph::InputValidity::Unchecked> children,
                     hgraph::State<hgraph::Bool> silent_rows, hgraph::Out<Schema> out) {
        silent_rows.set(publish_map_entries(out.base(), children.base(), silent_rows.get()));
    }
};
} // namespace keyed_detail

/// MAP-8, MAP-10: a child that can outlive its input needs a writer for
/// boundary inputs, projections and structural results. A plain local node
/// can write the element directly unless it owns its own endpoint topology.
template <bool OwnTerminal, class V>
hgraph::Port<V> keyed_map_child_result(hgraph::Wiring& wiring, hgraph::Port<V> source) {
    if constexpr (key_ticks::KeyTicks<V>::any && !keyed_detail::is_dictionary_form<V>::value) {
        // SET-1: a list's own node, a positional map's among them, does not tell
        // the enclosing map of a key without a value in a dictionary of it.
        return keyed_detail::parts_result(wiring, source);
    } else {
        const auto* node = source.node();
        if (node && source.path().empty()) {
            // A logical Port<V> can hide a REF<V> terminal (e.g. tsl_element).
            // The declared schema is needed even for a single split.
            const auto* type = node->builder.type().schema();
            if (type && hgraph::time_series_schema_equivalent(type->output_schema, keyed_detail::ts_meta<V>()) &&
                (!OwnTerminal || (node->builder.output_endpoint().empty() && type->output_endpoint_schema.empty()))) {
                return source;
            }
        } else if (!OwnTerminal) {
            return source;
        }
        if constexpr (keyed_detail::is_dictionary_form<V>::value) {
            return keyed_detail::dictionary_result(wiring, source);
        } else {
            return hgraph::wire<keyed_detail::MapChildForward<V>>(wiring, source).template as<V>();
        }
    }
}

namespace keyed_detail {
/// A set of its own that holds the members of `keys` and publishes a change of
/// membership alone, also where `keys` comes to be another set. `enters` gives
/// the value held for a key that comes. One that stays keeps its value.
struct FollowMembers {
    template <class Enters>
    static void run(const hgraph::TSSInputView& now_held, const hgraph::TSSOutputView& held, Enters enters) {
        if (!now_held.valid()) {
            if (held.valid()) {
                static_cast<void>(held.base().begin_mutation(held.evaluation_time()).invalidate());
            }
            return;
        }
        const bool first = !held.valid();
        auto mutation = held.begin_mutation(held.evaluation_time());
        if (first || now_held.base().delta_is_sampled_rebind()) {
            std::vector<hgraph::Value> gone;
            for (const auto& key : held.values()) {
                if (!now_held.contains(key)) {
                    gone.emplace_back(key);
                }
            }
            for (const auto& key : gone) {
                static_cast<void>(mutation.remove(key.view()));
            }
            for (const auto& key : now_held.values()) {
                if (!mutation.contains(key)) {
                    enters(mutation, key);
                }
            }
            if (first) {
                mutation.touch();
            }
            return;
        }
        // Between switches the set's own changes, which name a key without a
        // value too (MAP-10).
        for (const auto& key : now_held.removed()) {
            if (!now_held.contains(key) && mutation.contains(key)) {
                static_cast<void>(mutation.remove(key));
            }
        }
        for (const auto& key : now_held.added()) {
            if (now_held.contains(key) && !mutation.contains(key)) {
                enters(mutation, key);
            }
        }
    }
};

/// The node of `first_split_members`.
template <class Members>
struct SplitMemberValues;

template <class K>
struct SplitMemberValues<hgraph::TSS<K>> {
    static constexpr auto name = "hgl.map_split_member_values";

    static void eval(hgraph::In<"keys", hgraph::TSS<K>, hgraph::InputValidity::Unchecked> keys,
                     hgraph::In<"split", hgraph::TSS<K>, hgraph::InputActivity::Passive,
                                hgraph::InputValidity::Unchecked> split,
                     hgraph::Out<hgraph::TSS<K>> out) {
        const hgraph::TSSInputView& members = split;
        // Read once, in a cycle in which a key enters.
        std::optional<set<K>> held;
        FollowMembers::run(keys, out.base().as_set(), [&](auto& mutation, const auto& key) {
            if (!held.has_value()) {
                held.emplace();
                if (members.valid()) {
                    for (const auto& raw : members.values()) {
                        held->insert(key_of<K>(raw));
                    }
                }
            }
            const auto found = held->find(key_of<K>(key));
            if (found == held->end()) {
                static_cast<void>(mutation.add(key));
            } else {
                const hgraph::Value first{*found};
                static_cast<void>(mutation.add(first.view()));
            }
        });
    }
};

/// MAP-2: the dictionary that a split set reads as, which has each member as the
/// entry of its own key. An entry ticks as its member enters, and not where a
/// member stays as the set comes to be another one (MAP-7). Where that one holds
/// another value of the member's key, the entry becomes that value
/// (`MapKeyedMembers`). The dictionary is not valid, and holds no key, while the
/// set is not valid.
template <class Dictionary>
struct MapMembers;

template <class K, class V>
struct MapMembers<hgraph::TSD<K, V>> {
    static constexpr auto name = "hgl.map_members";

    static void eval(hgraph::In<"members", hgraph::TSS<K>, hgraph::InputValidity::Unchecked> members,
                     hgraph::Out<hgraph::TSD<K, V>> out) {
        run(members, out, [](const K&) {});
    }

    /// `stays` is given each member of another set whose key has an entry.
    template <class Stays>
    static void run(const hgraph::TSSInputView& given, const hgraph::Out<hgraph::TSD<K, V>>& out, Stays stays) {
        if (!given.valid()) {
            if (out.valid()) {
                fn_invalidate(out);
            } else {
                drop_left_keys(out.base());
            }
            return;
        }
        const auto where = std::source_location::current();
        const auto enter = [&](const K& member) {
            if (!out.contains(member)) {
                // TYPE-25.7: a child reads the plain value of a member.
                publisher<V>::whole(added_entry(out, member), plain(member), where);
            }
        };
        const auto leave = [&](const K& member) {
            detail::withdraw_leaving_key(out.base(), hgraph::Value{member}.view());
            static_cast<void>(out.erase(member));
        };
        const bool first = !out.valid();
        remember_validity(out);
        if (first || given.base().delta_is_sampled_rebind()) {
            // Another set than the last one: compare the members by key.
            std::vector<K> gone;
            for (const auto& [raw, child] : out.items()) {
                static_cast<void>(child);
                if (K key = key_of<K>(raw); !given.contains(hgraph::Value{key}.view())) {
                    gone.push_back(std::move(key));
                }
            }
            for (const auto& key : gone) {
                leave(key);
            }
            bool empty = true;
            for (const auto& raw : given.values()) {
                empty = false;
                const K member = key_of<K>(raw);
                if (out.contains(member)) {
                    stays(member);
                } else {
                    enter(member);
                }
            }
            if (first && empty) {
                touch_dictionary(out);
            }
            return;
        }
        for (const auto& raw : given.removed()) {
            if (const K key = key_of<K>(raw); !given.contains(raw) && out.contains(key)) {
                leave(key);
            }
        }
        for (const auto& raw : given.added()) {
            if (given.contains(raw)) {
                enter(key_of<K>(raw));
            }
        }
    }
};

/// MAP-2, TYPE-25.4: the copy that a split argument's children read has the keys
/// that the argument holds, at any depth of an entry. A whole write leaves each
/// key that stays as it was, so one that differs is replaced here, and its
/// collection ticks where it has a value. One without a value stays so, as its
/// keys are the same ones (SET-1). `from` takes them of a value that has just
/// been published to `out`. `follow` takes them of a connection, in each part of
/// it that follows another one than before.
template <class S>
struct HeldKeys {
    static constexpr bool any = false;

    template <class T>
    static void from(const hgraph::TSOutputView&, const T&) {}
    static void follow(const hgraph::TSOutputView&, const hgraph::TSInputView&, bool) {}
};

template <class K>
struct HeldKeys<hgraph::TSS<K>> {
    static constexpr bool any = detail::holds_key_parts<K>;

    static void from(const hgraph::TSOutputView& out, const set<K>& value) {
        const auto members = out.data_view().as_set();
        bool differed = false;
        for (const auto& raw : members.values()) {
            const auto found = value.find(key_of<K>(raw));
            if (found != value.end() && take_key<K>(raw, *found)) {
                differed = true;
            }
        }
        if (differed) {
            out.as_set().begin_mutation(out.evaluation_time()).touch();
        }
    }

    static void follow(const hgraph::TSOutputView& out, const hgraph::TSInputView& in, bool another) {
        if (!in.valid() || !(another || in.delta_is_sampled_rebind())) {
            return;
        }
        const auto members = in.as_set();
        set<K> value;
        for (const auto& raw : members.values()) {
            value.insert(key_of<K>(raw));
        }
        from(out, value);
    }
};

template <class K, class V>
struct HeldKeys<hgraph::TSD<K, V>> {
    static constexpr bool any = detail::holds_key_parts<K> || HeldKeys<V>::any;

    template <class T>
    static void from(const hgraph::TSOutputView& out, const T& value) {
        const auto held = out.as_dict();
        bool differed = false;
        for (const auto& [key, entry] : value) {
            const hgraph::Value named{key};
            if (!held.contains(named.view())) {
                continue;
            }
            differed = take(out, named.view(), key) || differed;
            if constexpr (HeldKeys<V>::any) {
                HeldKeys<V>::from(held.at(named.view()), entry);
            }
        }
        if (differed) {
            touch(out);
        }
    }

    static void follow(const hgraph::TSOutputView& out, const hgraph::TSInputView& in, bool another) {
        another = another || in.delta_is_sampled_rebind();
        if constexpr (detail::holds_key_parts<K>) {
            if (another) {
                const auto held = out.as_dict();
                const auto given = in.as_dict();
                bool differed = false;
                // SET-1: a key without a value is there too.
                for (const auto& [raw, child] : given.items()) {
                    static_cast<void>(child);
                    if (held.contains(raw)) {
                        differed = take(out, raw, key_of<K>(raw)) || differed;
                    }
                }
                if (differed && out.valid()) {
                    touch(out);
                }
            }
        }
        follow_entries(out, in, another);
    }

    /// The same without the keys of the dictionary itself.
    static void follow_entries(const hgraph::TSOutputView& out, const hgraph::TSInputView& in, bool another) {
        if constexpr (HeldKeys<V>::any) {
            const auto held = out.as_dict();
            const auto given = in.as_dict();
            const auto entry = [&](const auto& raw, const auto& child) {
                if (held.contains(raw)) {
                    HeldKeys<V>::follow(held.at(raw), child, another);
                }
            };
            // SET-1: a dictionary inside an entry can come to be another one with
            // no tick, as none of its keys has a value.
            if (key_ticks::KeyTicks<V>::any || another) {
                for (const auto& [raw, child] : given.items()) {
                    entry(raw, child);
                }
            } else {
                for (const auto& [raw, child] : given.modified_items()) {
                    entry(raw, child);
                }
            }
        }
    }

  private:
    static void touch(const hgraph::TSOutputView& out) {
        out.as_dict().begin_mutation(out.evaluation_time()).touch();
    }

    static bool take(const hgraph::TSOutputView& out, const hgraph::ValueView& named, const K& wanted) {
        const auto data = out.data_view().as_dict();
        return take_key<K>(data.key_at_slot(data.find_slot(named)), wanted);
    }
};

template <class C, auto N>
struct HeldKeys<hgraph::TSL<C, N>> {
    static constexpr bool any = HeldKeys<C>::any;

    template <class T>
    static void from(const hgraph::TSOutputView& out, const T& value) {
        for (std::size_t index = 0; index < value.size(); ++index) {
            HeldKeys<C>::from(out.indexed_child_at(index), value[index]);
        }
    }

    static void follow(const hgraph::TSOutputView& out, const hgraph::TSInputView& in, bool another) {
        another = another || in.delta_is_sampled_rebind();
        const auto size =
            std::min(out.data_view().indexed_child_count(), in.data_view().indexed_child_count());
        for (std::size_t index = 0; index < size; ++index) {
            HeldKeys<C>::follow(out.indexed_child_at(index), in.indexed_child_at(index), another);
        }
    }
};

template <class S>
    requires detail::bundle<S>
struct HeldKeys<S> {
    using positions = std::make_index_sequence<detail::field_count<S>>;
    template <std::size_t I>
    using Part = HeldKeys<typename detail::field_of<I, S>::schema>;

    static constexpr bool any = []<std::size_t... I>(std::index_sequence<I...>) {
        return (Part<I>::any || ...);
    }(positions{});

    template <class T>
    static void from(const hgraph::TSOutputView& out, const T& value) {
        const auto part = [&]<std::size_t I>(std::integral_constant<std::size_t, I>) {
            if constexpr (Part<I>::any) {
                if constexpr (detail::is_tuple<T>::value) {
                    Part<I>::from(out.indexed_child_at(I), std::get<I>(value));
                } else {
                    Part<I>::from(out.indexed_child_at(I), key_by::field_at<I>(value));
                }
            }
        };
        [&]<std::size_t... I>(std::index_sequence<I...>) {
            (part(std::integral_constant<std::size_t, I>{}), ...);
        }(positions{});
    }

    static void follow(const hgraph::TSOutputView& out, const hgraph::TSInputView& in, bool another) {
        another = another || in.delta_is_sampled_rebind();
        const auto part = [&]<std::size_t I>(std::integral_constant<std::size_t, I>) {
            if constexpr (Part<I>::any) {
                Part<I>::follow(out.indexed_child_at(I), in.indexed_child_at(I), another);
            }
        };
        [&]<std::size_t... I>(std::index_sequence<I...>) {
            (part(std::integral_constant<std::size_t, I>{}), ...);
        }(positions{});
    }
};

/// The node of `map_keyed_split`.
template <class Dictionary>
struct MapKeyedSplit;

template <class K, class V>
struct MapKeyedSplit<hgraph::TSD<K, V>> {
    using Schema = hgraph::TSD<K, V>;
    using Value = V;
    static constexpr auto name = "hgl.map_keyed_split";

    static void eval(hgraph::In<"source", Schema, hgraph::InputValidity::Unchecked> source,
                     hgraph::In<"keys", hgraph::TSS<K>, hgraph::InputValidity::Unchecked> keys,
                     hgraph::Out<Schema> out) {
        split_entries(out.base(), source.base(), keys);
        // The keys of the dictionary itself go to the children by
        // `first_split_keys`, so only what an entry holds is taken here.
        // Either input alone can tell that the dictionary is another one (MAP-7).
        const bool another = source.base().delta_is_sampled_rebind() || keys.base().delta_is_sampled_rebind();
        HeldKeys<Schema>::follow_entries(out.base(), source.base(), another);
    }
};

/// The same where the values hold dictionaries (`map_rows_split`).
template <class Dictionary>
struct MapKeyedRowsSplit;

template <class K, class V>
struct MapKeyedRowsSplit<hgraph::TSD<K, V>> {
    using Schema = hgraph::TSD<K, V>;
    static constexpr auto name = "hgl.map_keyed_split";

    static void eval(hgraph::In<"source", Schema, hgraph::InputValidity::Unchecked> source,
                     hgraph::In<"keys", hgraph::TSS<K>, hgraph::InputValidity::Unchecked> keys,
                     hgraph::In<"rows", hgraph::SIGNAL, hgraph::InputValidity::Unchecked>,
                     hgraph::Out<Schema> out) {
        MapKeyedSplit<Schema>::eval(std::move(source), std::move(keys), std::move(out));
    }
};

/// MAP-2, TYPE-25: the same of a set two of whose members can be one key and
/// differ. The state is the members that the entries hold.
template <class Dictionary>
struct MapKeyedMembers;

template <class K, class V>
struct MapKeyedMembers<hgraph::TSD<K, V>> {
    using Held = configured<set<K>>;
    static constexpr auto name = "hgl.map_keyed_members";

    static void start(hgraph::State<Held> state) { state.set(Held{}); }

    static void eval(hgraph::In<"members", hgraph::TSS<K>, hgraph::InputValidity::Unchecked> members,
                     hgraph::State<Held> state, hgraph::Out<hgraph::TSD<K, V>> out) {
        const hgraph::TSSInputView& given = members;
        auto& held = state.modify().held;
        const bool another = !given.valid() || !out.valid() || given.base().delta_is_sampled_rebind();
        MapMembers<hgraph::TSD<K, V>>::run(given, out, [&](const K& member) {
            const auto found = held.find(member);
            if (found == held.end() || !detail::identical<K>(*found, member)) {
                publisher<V>::whole(out.at(member), plain(member), std::source_location::current());
                if constexpr (HeldKeys<V>::any) {
                    HeldKeys<V>::from(out.base().as_dict().at(hgraph::Value{member}.view()), plain(member));
                }
            }
        });
        if (another) {
            held.clear();
            if (given.valid()) {
                for (const auto& raw : given.values()) {
                    held.insert(key_of<K>(raw));
                }
            }
            return;
        }
        for (const auto& raw : given.removed()) {
            if (!given.contains(raw)) {
                held.erase(key_of<K>(raw));
            }
        }
        for (const auto& raw : given.added()) {
            if (given.contains(raw)) {
                held.insert(key_of<K>(raw));
            }
        }
    }
};
} // namespace keyed_detail

/// MAP-2, MAP-5: `members`, a set that a map splits, as the dictionary of the
/// form `Dictionary` that its children read their members of. It is a node's own
/// output, so its keys and entries are as stable as `map_split` makes them.
template <class Dictionary>
hgraph::WiringPortRef map_members(hgraph::Wiring& wiring, const hgraph::WiringPortRef& members) {
    using K = typename keyed_form<Dictionary>::type::key_type;
    using Node = std::conditional_t<detail::holds_key_parts<K>, keyed_detail::MapKeyedMembers<Dictionary>,
                                    keyed_detail::MapMembers<Dictionary>>;
    return hgraph::wire<Node>(wiring, hgraph::Port<hgraph::TSS<K>>{wiring, members}).erased();
}

/// MAP-2, TYPE-25: `map_split` of a split dictionary of the form `Dictionary`,
/// whose values hold keys with parts. After a switch its children read the keys
/// that the dictionary switched to holds.
template <class Dictionary>
hgraph::WiringPortRef map_keyed_split(hgraph::Wiring& wiring, const hgraph::WiringPortRef& dictionary) {
    using V = typename keyed_detail::MapKeyedSplit<Dictionary>::Value;
    if constexpr (!keyed_detail::HeldKeys<V>::any) {
        // Such keys only in a part that is one endpoint, published whole.
        return map_rows_split<V>(wiring, dictionary);
    } else {
        if (key_sets_detail::owned_dictionary(dictionary)) {
            return dictionary;
        }
        const hgraph::Port<Dictionary> source{wiring, dictionary};
        const hgraph::Port<void> keys{wiring, key_sets_detail::dictionary_keys(dictionary)};
        if constexpr (key_ticks::KeyTicks<V>::any) {
            const hgraph::Port<void> rows{wiring, key_ticks::row_key_ticks<V>(wiring, dictionary)};
            return hgraph::wire<keyed_detail::MapKeyedRowsSplit<Dictionary>>(wiring, source, keys, rows).erased();
        } else {
            return hgraph::wire<keyed_detail::MapKeyedSplit<Dictionary>>(wiring, source, keys).erased();
        }
    }
}

/// MAP-5, TYPE-25: `first_split_keys` of a split set of the form `Members`, as
/// the program gives it: a set holds the value that brought each of its members.
template <class Members>
hgraph::WiringPortRef first_split_members(hgraph::Wiring& wiring, const hgraph::WiringPortRef& keys,
                                          const hgraph::WiringPortRef& members) {
    return hgraph::wire<keyed_detail::SplitMemberValues<Members>>(
               wiring, hgraph::Port<Members>{wiring, keys}, hgraph::Port<Members>{wiring, members})
        .erased();
}

/// MAP-10, SET-1: expose the keys of a map's live children and the ticks of
/// what they publish.
template <class K, class V>
hgraph::Port<hgraph::TSD<K, V>> published_map_entries(
    hgraph::Wiring& wiring, hgraph::Port<hgraph::TSD<K, V>> children
) {
    return hgraph::wire<keyed_detail::PublishedMapEntries<K, V>>(wiring, children)
        .template as<hgraph::TSD<K, V>>();
}

// ---- A key with parts as a connection (TYPE-25.7) ----------------------------

namespace keyed_detail {
/// The node of `given_key`.
template <class K, class Form>
struct GivenKey {
    static constexpr auto name = "hgl.given_key";

    static void eval(hgraph::In<"key", hgraph::TS<K>> key, hgraph::Out<Form> out) {
        const K held = checked_whole(key);
        publisher<Form>::whole(out, plain(held), std::source_location::current());
    }
};

/// The node of `key_port`.
template <class K>
struct KeyPort {
    using Plain = hgraph::TS<plain_key_t<K>>;
    static constexpr auto name = "hgl.key_port";

    static void eval(hgraph::In<"given", Plain, hgraph::InputValidity::Unchecked> given,
                     hgraph::Out<hgraph::TS<K>> out) {
        auto held = whole<Plain>::read(given);
        if (!held.has_value()) {
            if (out.valid()) {
                fn_invalidate(out);
            }
            return;
        }
        const K key{*std::move(held)};
        if (!out.valid() || !(out.value().template checked_as<K>() == key)) {
            out.set(key);
        }
    }
};
} // namespace keyed_detail

/// MAP-9, TYPE-25.7: the connection, of the form `Form`, of the plain value that
/// `key` holds: the key that hgraph gives a mapped child.
template <class Form, class K>
hgraph::Port<Form> given_key(hgraph::Wiring& wiring, const hgraph::Port<hgraph::TS<K>>& key) {
    return hgraph::wire<keyed_detail::GivenKey<K, Form>>(wiring, key);
}

/// SVC-5, TYPE-25: the connection of the key `K` that the plain value `given`
/// is. It keeps the value that brought a key, and does not tick for another
/// value of it.
template <class K>
hgraph::Port<hgraph::TS<K>> key_port(hgraph::Wiring& wiring,
                                     const hgraph::Port<hgraph::TS<plain_key_t<K>>>& given) {
    return hgraph::wire<keyed_detail::KeyPort<K>>(wiring, given);
}

// ---- A dictionary's entry (TIME-1, TIME-9, EXPR-7) -------------------------
//
// TIME-1: "A child of a collection (TIME-9), an element, a field or an
// entry, is an endpoint whether or not it is valid". hgraph has a child of a
// dictionary only for a key it holds: the entry of a key it does not hold is
// one that is not valid, not modified and has no delta. Each read of one
// below is checked when it runs, whatever the compiler proved of it.

namespace keyed_detail {
/// The key type of the dictionary endpoint `E`.
template <class E>
using key_of_t = typename std::remove_cvref_t<E>::key_type;

/// The form of an entry of the dictionary endpoint `E`.
template <class E>
using entry_schema_t = typename std::remove_cvref_t<E>::value_schema;

/// Whether `E` is hgraph's view of an output.
template <class E>
concept is_output_view = requires(const E& view) {
    { view.base() } -> std::convertible_to<const hgraph::TSOutputView&>;
};

/// hgraph's view of the entry of `key`, which `book` holds. An output's is the
/// one that a write takes, `at`, which adds nothing for a key that is there.
template <class E>
auto held_entry(const E& book, const key_of_t<E>& key) {
    if constexpr (is_output_view<E>) {
        return book.at(key);
    } else {
        return book.at_slot(book.find_slot(key));
    }
}

/// The entry of `key` of `book`, where it holds the key: hgraph's view of
/// the child, read and never made (an output's `at` would add the key).
template <class E>
auto entry_view(const E& book, const key_of_t<E>& key) -> std::optional<decltype(held_entry(book, key))> {
    detail::check_selected_key(key);
    detail::count_probe();
    if constexpr (is_output_view<E>) {
        if (!book.contains(key)) {
            return std::nullopt;
        }
        detail::count_probe();
        return held_entry(book, key);
    } else {
        const std::size_t slot = book.find_slot(key);
        if (slot == hgraph::TS_DATA_NO_CHILD_ID) {
            return std::nullopt;
        }
        return book.at_slot(slot);
    }
}
} // namespace keyed_detail

/// The logical entry at `key`, including where it has no current view
/// (TIME-1). A read of a bound entry looks it up when used.
template <class E, class K>
auto keyed_child(const E& book, const K& key) {
    using View = std::remove_cvref_t<decltype(detail::viewed(book))>;
    using V = decltype(keyed_detail::held_entry(detail::viewed(book), key));
    if constexpr (is_keyed<keyed_detail::key_of_t<View>>::value) {
        // Also where there is no dictionary to look in.
        const keyed_detail::key_of_t<View>& selected = key;
        detail::check_selected_key(selected);
    }
    if (detail::present(book)) {
        auto entry = keyed_detail::entry_view(detail::viewed(book), key);
        if (entry.has_value()) {
            return Child<V>::entry(std::move(*entry));
        }
    }
    return Child<V>{};
}

namespace keyed_detail {

/// `out[key]`, or an entry of one, read in an evaluation that holds its writes
/// (TIME-1, TIME-7): `writes`, what the evaluation has written of the entry, or
/// none, over `held`, the entry as the evaluation began. A key that the
/// dictionary has not, or has no more (`gone`), is an endpoint that is not valid,
/// and the second still says when it was last published (TIME-9). It
/// reads the evaluation's own state, so it is used before the next write.
template <class S, class H>
class KeyedEntry {
  public:
    using schema = S;
    using Value = typename keyed_form<S>::type;

    KeyedEntry() = default;
    KeyedEntry(const KeyedWrites<S>* writes, H held, bool gone)
        : writes_(writes), held_(std::move(held)), gone_(gone) {}

    /// A write of an entry makes it valid.
    [[nodiscard]] bool valid() const {
        if constexpr (detail::is_dict<Value>::value && detail::can_resize<S>) {
            // END-7: its own entries can have the length of a list and no value.
            if (writes_ != nullptr) {
                return dictionary_holds(*writes_, detail::data_if_present(held_));
            }
        }
        return writes_ != nullptr || (!gone_ && fn_valid(held_));
    }

    /// Read whole, an entry that is not valid is no null (TIME-1).
    [[nodiscard]] bool is_entry() const noexcept { return true; }

    /// Whether the dictionary has the entry after the writes so far.
    [[nodiscard]] bool held_entry() const { return writes_ != nullptr || (!gone_ && detail::present(held_)); }

    /// The entry's value now, or nothing where it is not valid.
    std::optional<Value> staged_whole() const {
        if (gone_) {
            return std::nullopt;
        }
        if (writes_ == nullptr) {
            return whole<S>::read(held_);
        }
        return detail::whole_after(*writes_, held_);
    }

    /// END-9: whether this one, a window, holds its minimum.
    [[nodiscard]] bool staged_all_valid() const
        requires detail::is_window<S>::value
    {
        return !gone_ && (writes_ == nullptr ? fn_all_valid(held_) : detail::window_after(*writes_, held_).all_valid);
    }

    /// TIME-9: whether every entry of this one, a dictionary, is valid.
    [[nodiscard]] bool staged_all_valid() const
        requires detail::is_dict<Value>::value
    {
        return !gone_ && (writes_ == nullptr ? fn_all_valid(held_) : every_entry_valid(*writes_, held_));
    }

    /// What the evaluation has written of the entry, or none.
    const KeyedWrites<S>* writes() const noexcept { return writes_; }

    /// The entry as the evaluation began.
    const H& held() const noexcept { return held_; }

    /// Whether the evaluation has taken the entry, or what it is in, and has not
    /// written it since.
    bool gone() const noexcept { return gone_; }

  private:
    const KeyedWrites<S>* writes_{};
    H held_{};
    bool gone_{};
};

/// The entry of `key` of a dictionary: `writes`, those of the dictionary or
/// none, over `held`, the entry of `key` as the evaluation began. One with parts
/// is read part by part (part_writes.h). `gone`: the dictionary itself is, and
/// nothing is written of it since.
template <class K, class V, class H>
auto staged_entry(const KeyedWrites<hgraph::TSD<K, V>>* writes, H held, const K& key, bool gone = false) {
    const KeyedWrites<V>* child = nullptr;
    if (writes != nullptr) {
        if (const auto found = writes->entries.find(key); found != writes->entries.end()) {
            gone = !found->second.member.current;
            child = gone ? nullptr : &found->second.child;
        }
    }
    if constexpr (detail::staged_parts<V>) {
        return StagedPart<H, const KeyedWrites<V>>{child, std::move(held), true, gone};
    } else {
        return KeyedEntry<V, H>{child, std::move(held), gone};
    }
}

/// TIME-9: whether each entry is valid, `writes` being over `held`, the dictionary
/// as the evaluation began, or the optional one that is not asked. One that is not
/// valid can hold entries with the length of a list and no value (END-7).
template <class K, class V, class E>
bool every_entry_valid(const KeyedWrites<hgraph::TSD<K, V>>& writes, const E& held) {
    if (detail::can_resize<V> ? detail::present(held) : fn_valid(held)) {
        for (const auto& [raw, child] : detail::viewed(held).items()) {
            if (!writes.entries.contains(key_of<K>(raw)) && !detail::asked_valid(child)) {
                return false;
            }
        }
    }
    for (const auto& [key, entry] : writes.entries) {
        if (entry.member.current && !detail::asked_valid(staged_entry(&writes, keyed_child(held, key), key))) {
            return false;
        }
    }
    return true;
}

/// END-7: whether the dictionary `held` with `writes` over it is valid: an empty one
/// is, and one with an entry that holds a value. Asked where an entry can have the
/// length of a list and no value, and only once it is written. `held` is the data, or
/// none, as that is all there is of a dictionary within an entry (`DataPart`).
template <class K, class V>
bool dictionary_holds(const KeyedWrites<hgraph::TSD<K, V>>& writes, const hgraph::TSDataView& held) {
    using Writes = KeyedWrites<hgraph::TSD<K, V>>;
    bool empty = true;
    for (const auto& [key, entry] : writes.entries) {
        if (entry.member.current) {
            empty = false;
            if (fn_valid(staged_entry(&writes, detail::DataPart<V>{Writes::initial(held, key)}, key))) {
                return true;
            }
        }
    }
    if (held.valid()) {
        for (const auto& [raw, child] : held.as_dict().items()) {
            if (!writes.entries.contains(key_of<K>(raw))) {
                empty = false;
                if (detail::holds_entry_value(child)) {
                    return true;
                }
            }
        }
    }
    return empty;
}

/// TIME-1, TIME-7: the dictionary `held` as the evaluation began with `writes` over
/// it. An entry with no value is left out. Nothing where one that has a value
/// cannot be read whole.
template <class K, class V, class E>
std::optional<typename keyed_form<hgraph::TSD<K, V>>::type>
read_over(const KeyedWrites<hgraph::TSD<K, V>>& writes, const E& held) {
    typename keyed_form<hgraph::TSD<K, V>>::type now;
    const auto take = [&now](const K& key, const auto& entry) {
        if (!fn_valid(entry)) {
            return true;
        }
        auto read = detail::read_whole(entry);
        if (!read.has_value()) {
            return false;
        }
        now.insert_or_assign(key, *std::move(read));
        return true;
    };
    if (fn_valid(held)) {
        for (const auto& [raw, child] : detail::viewed(held).items()) {
            const K key = key_of<K>(raw);
            const auto at = writes.entries.find(key);
            if (at == writes.entries.end()) {
                if (!take(key, child)) {
                    return std::nullopt;
                }
            } else if constexpr (detail::holds_key_parts<K>) {
                // The write can name the key by another value than the one held
                // (TYPE-25.4).
                if (at->second.member.current && !take(key, staged_entry(&writes, keyed_child(held, key), key))) {
                    return std::nullopt;
                }
            }
        }
    }
    for (const auto& [key, entry] : writes.entries) {
        if constexpr (detail::holds_key_parts<K>) {
            if (now.contains(key)) {
                continue;
            }
        }
        if (entry.member.current && !take(key, staged_entry(&writes, keyed_child(held, key), key))) {
            return std::nullopt;
        }
    }
    return now;
}

} // namespace keyed_detail

/// `out[key]` read in an evaluation (TIME-1, TIME-7): what its writes so far
/// have made of the entry.
template <class O, class K>
auto keyed_child(const KeyedEvaluation<O>& out, const K& key) {
    using Schema = schema_of<O>;
    const typename keyed_form<Schema>::type::key_type& wanted = key;
    return keyed_detail::staged_entry(&out.writes(), keyed_child(out.original_output(), key), wanted,
                                      out.cleared());
}

/// The same of an entry of a dictionary that is a part of a result or of an entry,
/// `out.book[key]`, `out[outer].book[key]` (part_writes.h).
template <class E, class W, class K>
auto keyed_child(const StagedPart<E, W>& book, const K& key) {
    const typename keyed_form<schema_of<E>>::type::key_type& wanted = key;
    return keyed_detail::staged_entry(book.keyed_writes(), keyed_child(book.original(), key), wanted,
                                      book.cleared());
}

/// TIME-9, END-6: the node's own writes do not move it within the evaluation.
template <class S, class H>
std::optional<datetime> fn_last_modified(const keyed_detail::KeyedEntry<S, H>& entry) {
    return fn_last_modified(entry.held());
}

/// The same of an entry below another, `out[outer][key]`.
template <class S, class H, class K>
auto keyed_child(const keyed_detail::KeyedEntry<S, H>& parent, const K& key) {
    const typename keyed_form<S>::type::key_type& wanted = key;
    return keyed_detail::staged_entry(parent.writes(), keyed_child(parent.held(), key), wanted, parent.gone());
}

/// Fails with `value.index_out_of_range` where `index` names no position of `Place`, a
/// fixed list in an entry of a dictionary (EXPR-3, EXPR-7). It needs no list, so a node
/// asks this before `entry_takes`, and no key is added for it.
template <class Place>
    requires(detail::list_schema<schema_of<Place>>::value && !detail::list_schema<schema_of<Place>>::growing)
void check_position(i64 index, std::source_location where = std::source_location::current()) {
    static_cast<void>(detail::list_position(index, detail::list_schema<schema_of<Place>>::size, where));
}

/// Whether an assignment of `value` to `Place`, an entry of a dictionary or a part of
/// one, writes anything (TIME-7g). `entry` is that entry as `keyed_child` reads it, which
/// adds no key. A delta that gives a part no value adds no entry for it, so a node asks
/// this before `out_entry` adds the key: the dictionary then stays as it is, with no
/// value where it had none. A delta that names what the type has not fails here, as its
/// publication would (TYPE-16i).
template <class Place, class E, class V>
bool entry_takes([[maybe_unused]] const E& entry, [[maybe_unused]] const V& value,
                 [[maybe_unused]] std::source_location where = std::source_location::current()) {
    using S = schema_of<Place>;
    using Delta = typename endpoint_read<S>::delta_type;
    if constexpr (!detail::staged_parts<S> || std::is_same_v<V, schema_value_t<S>>) {
        return true;
    } else if constexpr (std::is_same_v<V, Delta>) {
        if constexpr (requires { entry.held_entry(); }) {
            return entry.held_entry() || keyed_detail::gives_entry<S>(value, where);
        } else {
            return detail::present(entry) || keyed_detail::gives_entry<S>(value, where);
        }
    } else if constexpr (detail::is_nullable_delta<Delta>::value) {
        // The delta of V is one of `V?` too, as `publish` takes it.
        if constexpr (std::is_same_v<V, typename Delta::delta_type>) {
            return entry_takes<Place>(entry, Delta(value), where);
        } else {
            return true;
        }
    } else {
        return true;
    }
}

/// TIME-1, ERR-14: require a valid child for a structure read. TIME-9a.3
/// reads no element or entry payload, so validity of the whole is unnecessary.
template <class E>
const E& checked_structure_view(const E& values, std::source_location where) {
    if (!fn_valid(values)) {
        unset_read("the child read is not valid", where);
    }
    return values;
}

/// EXPR-2: a sequenced argument must keep a temporary child alive until
/// the following key has been evaluated.
template <class V>
Child<V> checked_structure_view(Child<V>&& values, std::source_location where) {
    checked_structure_view(values, where);
    return std::move(values);
}

/// What a loop over `values` binds in each pass where the whole has no value to
/// read (TIME-9a.3): each entry of a dictionary, its key, without the key's parts
/// (TYPE-25.7), and the child itself, and each element of a list. "A key whose entry is not valid is left out ...
/// A list's position that has no value is counted, and a loop has a pass for it".
template <class E>
auto child_entries(const E& values) {
    if constexpr (detail::list_schema<schema_of<E>>::value) {
        std::vector<decltype(child(values, i64{0}))> entries;
        const auto size = detail::present(values) ? detail::viewed(values).size() : 0;
        for (std::size_t at = 0; at < size; ++at) {
            entries.push_back(child(values, static_cast<i64>(at)));
        }
        return entries;
    } else {
        using K = typename keyed_form<schema_of<E>>::type::key_type;
        std::vector<std::pair<plain_key_t<K>, decltype(keyed_child(values, std::declval<const K&>()))>> entries;
        if (detail::present(values)) {
            for (const auto& [view, entry] : detail::viewed(values).items()) {
                if (fn_valid(entry)) {
                    const K key = keyed_detail::key_of<K>(view);
                    entries.emplace_back(plain(key), keyed_child(values, key));
                }
            }
        }
        return entries;
    }
}

/// The keys or the size of `values`, whose elements have no whole value: a
/// dictionary or a list of empty ones (TIME-9a.3: `len`, `keys`, `has` and
/// `in` "read no entry's value").
template <class E>
auto structure(const E& values) {
    using Whole = schema_value_t<schema_of<E>>;
    Whole made{};
    if constexpr (detail::list_schema<schema_of<E>>::value) {
        if constexpr (detail::list_schema<schema_of<E>>::growing) {
            made.resize(detail::present(values) ? detail::viewed(values).size() : 0);
        }
    } else {
        for (const auto& entry : child_entries(values)) {
            made.try_emplace(entry.first);
        }
    }
    return made;
}

/// `valid(book[key])` (END-1, TIME-9): whether the dictionary holds the key
/// and its entry is valid.
template <class E>
bool keyed_entry_valid(const E& book, const keyed_detail::key_of_t<E>& key) {
    const auto entry = keyed_detail::entry_view(book, key);
    return entry.has_value() && fn_valid(*entry);
}

/// COLL-2, TIME-9a.3: probe only the requested entry of a checked view.
/// As for an ordinary dictionary, reject unstable keys before lookup (TYPE-1).
template <class E>
bool structural_has(const E& book, const keyed_detail::key_of_t<detail::viewed_t<E>>& key,
                    std::source_location where = std::source_location::current()) {
    detail::check_stable_key(key, where);
    return keyed_entry_valid(detail::viewed(book), key);
}

/// A set or a dictionary input in a call that asks for its size, its keys or
/// one member, which needs no copy of it. It refers to the input.
template <class E>
class ReadableInput {
  public:
    explicit ReadableInput(const E& input) : input_(&input) {}

    [[nodiscard]] const auto& view() const { return detail::viewed(*input_); }

  private:
    const E* input_;
};

/// The input `input` of such a call, checked as a read of it whole is
/// (`checked_whole`, TIME-1, ERR-14), at the same point of the evaluation.
template <class E>
ReadableInput<E> readable_input(const E& input, std::source_location where = std::source_location::current()) {
    if (!detail::readable(input)) {
        if constexpr (detail::is_child<E>::value) {
            unset_read("the child read has no complete value", where);
        } else {
            unset_read(whole<schema_of<E>>::read_error(input), where);
        }
    }
    return ReadableInput<E>{input};
}
template <class E>
ReadableInput<E> readable_input(const E&& input, std::source_location where = {}) = delete;

/// `len(x)` of a set or a dictionary input (COLL-1, NUM-2): the members, or the
/// entries that hold a value (TIME-1). hgraph keeps the number of a dictionary's
/// keys, those with no value among them, so its entries are counted.
template <class E>
[[nodiscard]] i64 len_input(const ReadableInput<E>& input,
                            std::source_location where = std::source_location::current()) {
    const auto& view = input.view();
    if constexpr (keyed_detail::is_dictionary_form<schema_of<E>>::value) {
        std::size_t entries = 0;
        keyed_detail::any_held_entry(view, [&](std::size_t) {
            ++entries;
            return false;
        });
        return detail::checked_length(entries, where);
    } else {
        return detail::checked_length(view.size(), where);
    }
}

/// `has(x, key)` of a set or a dictionary input (COLL-2, COLL-3): one lookup.
template <class E>
[[nodiscard]] bool has_input(const ReadableInput<E>& input,
                             const typename keyed_form<schema_of<E>>::type::key_type& key,
                             std::source_location where = std::source_location::current()) {
    detail::check_stable_key(key, where);
    if constexpr (keyed_detail::is_dictionary_form<schema_of<E>>::value) {
        return keyed_entry_valid(input.view(), key);
    } else {
        detail::count_probe();
        return input.view().contains(key);
    }
}

/// `key in x` of the same (COLL-6, COLL-11).
template <class E>
[[nodiscard]] bool in_input(const typename keyed_form<schema_of<E>>::type::key_type& key,
                            const ReadableInput<E>& input,
                            std::source_location where = std::source_location::current()) {
    return has_input(input, key, where);
}

/// `keys(x)` of a dictionary input as a value (SET-1): it copies the keys of the
/// entries that hold a value, and no entry.
template <class E>
[[nodiscard]] auto keys_input(const ReadableInput<E>& input) {
    using K = typename keyed_form<schema_of<E>>::type::key_type;
    const auto& view = input.view();
    set<K> keys;
    keys.reserve(view.size());
    keyed_detail::any_held_entry(view, [&](std::size_t slot) {
        keys.insert(keyed_detail::key_of<K>(view.key_at_slot(slot)));
        return false;
    });
    return keys;
}

/// TYPE-11, END-9: a window entry is all valid at its own minimum.
template <class E>
bool keyed_entry_all_valid(const E& book, const keyed_detail::key_of_t<E>& key) {
    return fn_all_valid(keyed_child(book, key));
}

/// `modified(book[key])` (END-2): whether the entry published in the cycle.
template <class E>
bool keyed_entry_modified(const E& book, const keyed_detail::key_of_t<E>& key) {
    const auto entry = keyed_detail::entry_view(book, key);
    return entry.has_value() && fn_modified(*entry);
}

/// `last_modified(book[key])` (END-6): null where the entry is not valid.
template <class E>
std::optional<datetime> keyed_entry_last_modified(const E& book, const keyed_detail::key_of_t<E>& key) {
    const auto entry = keyed_detail::entry_view(book, key);
    if (!entry.has_value()) {
        return std::nullopt;
    }
    return fn_last_modified(*entry);
}

/// `delta_value(book[key])` (END-3, ERR-14) where its place is no `result`:
/// the entry's delta, which fails with `value.unset_read` where it has none,
/// a key the dictionary does not hold among them.
template <class E>
auto keyed_entry_delta(const E& book, const keyed_detail::key_of_t<E>& key,
                       std::source_location where = std::source_location::current()) ->
    typename endpoint_read<keyed_detail::entry_schema_t<E>>::delta_type {
    const auto entry = keyed_detail::entry_view(book, key);
    if (!entry.has_value()) {
        unset_read("the delta of an entry the dictionary does not hold is read", where);
    }
    return fn_delta_value(*entry, where);
}

/// `delta_value(book[key])` where its place takes a `result` (ERR-14): `err`
/// coded `value.unset_read` where the entry has no delta.
template <class E>
auto keyed_entry_delta_checked(const E& book, const keyed_detail::key_of_t<E>& key)
    -> result<typename endpoint_read<keyed_detail::entry_schema_t<E>>::delta_type> {
    const auto entry = keyed_detail::entry_view(book, key);
    if (!entry.has_value()) {
        return detail::unset_result("the delta of an entry the dictionary does not hold is read");
    }
    return fn_delta_value_checked(*entry);
}

} // namespace hglrt

namespace hglrt::testing::detail {

/// What each cell of a trace of a set publishes (TST-9): a delta as it is,
/// and a set written whole as its change from what the earlier cells left,
/// "a T whole, which replaces what the input held": the members it adds and
/// those it leaves out. A set given the members it holds is then a delta
/// that names no change, which is no tick (TIME-7). Each delta names the value
/// that the input holds of a key, whichever the cell is written with (TYPE-25.4).
template <class K>
class Publisher<set<K>> {
  public:
    set_delta<K> operator()(const Cell<set<K>>& cell) {
        given_ = true;
        set_delta<K> delta;
        if (cell.index() == 0) {
            const set_delta<K>& written = std::get<0>(cell);
            for (const K& member : written.removed) {
                const auto at = held_.find(member);
                delta.removed.insert(at == held_.end() ? member : *at);
                held_.erase(member);
            }
            for (const K& member : written.added) {
                delta.added.insert(*held_.insert(member).first);
            }
            return delta;
        }
        const set<K>& whole = std::get<1>(cell).value;
        for (const K& member : whole) {
            if (!held_.contains(member)) {
                delta.added.insert(member);
            }
        }
        for (const K& member : held_) {
            if (!whole.contains(member)) {
                delta.removed.insert(member);
            }
        }
        for (const K& member : delta.removed) {
            held_.erase(member);
        }
        held_.insert(delta.added.begin(), delta.added.end());
        return delta;
    }

    /// Any delta of a set gives it a value, an empty one too (TIME-7).
    [[nodiscard]] bool valid() const { return given_; }

  private:
    set<K> held_{};
    bool given_ = false;
};

/// What each cell of a trace of a dictionary publishes (TST-9): a delta as
/// it is, and a dictionary written whole as each entry it gives, "the same
/// value again included" (TIME-7), and the removal of each key it leaves out.
/// Each entry is published as its own value's cell would be, after the
/// entry's earlier ones: whole where its value publishes whole, and as its
/// change from what it held otherwise, a set's members among them.
template <class K, class V>
class Publisher<dict<K, V>> {
  public:
    dict_delta<K, V> operator()(const Cell<dict<K, V>>& cell) {
        given_ = true;
        dict_delta<K, V> delta;
        if (cell.index() == 0) {
            const dict_delta<K, V>& written = std::get<0>(cell);
            for (const K& key : written.removed) {
                const auto at = entries_.find(key);
                delta.removed.insert(at == entries_.end() ? key : at->first);
                entries_.erase(key);
            }
            for (const auto& given : written.updated) {
                publish_entry(entries_, given.first, delta.updated, [&given](Publisher<V>& entry) -> delta_t<V> {
                    // The delta of a nullable that publishes whole (`nullable_delta`)
                    // holds the optional it published (TYPE-16), the entry's own cell.
                    if constexpr (hglrt::detail::is_optional<V>::value && publishes_whole<V>) {
                        static_cast<void>(entry(given.second.value));
                        return given.second;
                    } else {
                        return entry(given.second);
                    }
                });
            }
            return delta;
        }
        const dict<K, V>& whole = std::get<1>(cell).value;
        for (const auto& given : whole) {
            publish_entry(entries_, given.first, delta.updated, [&given](Publisher<V>& entry) -> delta_t<V> {
                if constexpr (publishes_whole<V>) {
                    return entry(given.second);
                } else {
                    return entry(Cell<V>{Whole<V>{given.second}});
                }
            });
        }
        for (auto at = entries_.begin(); at != entries_.end();) {
            if (whole.contains(at->first)) {
                ++at;
            } else {
                delta.removed.insert(at->first);
                at = entries_.erase(at);
            }
        }
        return delta;
    }

    [[nodiscard]] bool valid() const { return given_; }

  private:
    /// What each key held publishes from, by key.
    dict<K, Publisher<V>> entries_{};
    bool given_ = false;
};

} // namespace hglrt::testing::detail
