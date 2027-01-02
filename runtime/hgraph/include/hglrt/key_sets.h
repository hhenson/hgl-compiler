// Core's SET-1 dictionary key set, SET-3 difference and MAP-5 lifecycle key joins.
#pragma once

#include <hglrt/calls.h>

#include <hglrt/collections.h>
#include <hglrt/endpoints.h>

#include <hgraph/types/generated.h>

#include <cstddef>
#include <optional>
#include <source_location>
#include <span>
#include <type_traits>

namespace hglrt {

/// MAP-5: select the keys of every split input, any split input, or the first.
enum class MapKeyJoin { Inner, Outer, Left };

/// MAP-2, TIME-10: sample a changed dictionary binding for its mapped readers.
hgraph::WiringPortRef map_split(hgraph::Wiring& wiring, const hgraph::WiringPortRef& dictionary);

/// The same of a dictionary whose values hold dictionaries, whose keys can change
/// with no tick (SET-1, MAP-10). `row_keys` ticks as those of one do.
hgraph::WiringPortRef map_split(hgraph::Wiring& wiring, const hgraph::WiringPortRef& dictionary,
                                const hgraph::WiringPortRef& row_keys);

/// MAP-2, FN-16: carry each split entry's designation to a reference reader.
hgraph::WiringPortRef map_split_references(hgraph::Wiring& wiring, const hgraph::WiringPortRef& dictionary);

/// MAP-5, MAP-7: keep the map's lifecycle slots stable across explicit set switches.
hgraph::WiringPortRef explicit_map_keys(hgraph::Wiring& wiring, const hgraph::WiringPortRef& keys);

/// MAP-5: derive lifecycle keys from the split ports in callback parameter order.
hgraph::WiringPortRef joined_map_keys(
    hgraph::Wiring& wiring,
    std::span<const hgraph::WiringPortRef> inputs,
    std::span<const std::size_t> split,
    MapKeyJoin join
);

/// MAP-5, TYPE-25: `keys`, keys with parts, each as `dictionary` holds it when it
/// enters, or as `keys` does where `dictionary` has it not. Of a join, the split
/// arguments are taken from the last to the first, as the program gives them: a
/// copy that `map_split` keeps can hold the key of a dictionary given before.
/// `first_split_members` (keyed.h) does the same of a split set.
hgraph::WiringPortRef first_split_keys(
    hgraph::Wiring& wiring,
    const hgraph::WiringPortRef& keys,
    const hgraph::WiringPortRef& dictionary
);

namespace keyed_detail {
/// Bring a dictionary without a value in step with `source`, which holds keys
/// and no value either: a map whose children are all still silent (SET-1,
/// TIME-9). `keys` is the key set of `source`, whose changes stay true where
/// `source` is another dictionary than last time (CTRL-2).
void forward_silent(const hgraph::TSOutputView& target, const hgraph::TSInputView& source,
                    const hgraph::TSSInputView& keys);

/// MAP-10, TYPE-11: keep an owned map result in step with its source
/// across withdrawals, republications and changes of binding.
void forward_map_entry(const hgraph::TSOutputView& target, const hgraph::TSInputView& source);

/// TIME-10, CTRL-2: take what the valid `source` holds, as a reader that comes
/// to follow it does, with the keys of its entries without a value (SET-1).
void sample_map_entry(const hgraph::TSOutputView& target, const hgraph::TSInputView& source);

/// MAP-2, MAP-7, TIME-10: bring `target`, the copy of a split dictionary that a
/// map's children read, in step with `source`. `keys` is the key set of `source`.
void split_entries(const hgraph::TSOutputView& target, const hgraph::TSInputView& source,
                   const hgraph::TSSInputView& keys);

/// SET-1, CTRL-2: drop the keys that `target` holds without a value, as a
/// writer before this one or a source before this one left them. hgraph empties
/// a dictionary only where it is valid.
void drop_left_keys(const hgraph::TSOutputView& target);
} // namespace keyed_detail

namespace key_sets_detail {
// MAP-2, FN-16: the SDK dereferences split schemas at the map boundary.
// Carry the designation as a scalar through that boundary, then expose
// the original endpoint as a REF inside the child.
template <class V, bool Capture = false>
struct SplitReference {
    // ERR-8: a restarted part samples the held designation even when
    // another argument alone caused the restart.
    static constexpr bool schedule_on_start = Capture;
    static constexpr auto name = "hgl.split_reference";

    static void eval(hgraph::In<"entry", hgraph::TS<hgraph::TimeSeriesReference>,
                                hgraph::InputValidity::Unchecked> entry,
                     hgraph::Out<hgraph::REF<V>> out) {
        // MAP-8: an absent split is invalid even if another input keeps
        // this child alive. Publishing an empty REF would tick modified().
        if (!entry.valid()) {
            if (out.valid()) {
                static_cast<void>(out.begin_mutation(out.evaluation_time()).invalidate());
            }
            return;
        }
        const auto reference = entry.value();
        if (!out.valid() || !(out.value().template checked_as<hgraph::TimeSeriesReference>() == reference)) {
            out.set(reference);
        }
    }
};

/// The membership port of a dictionary, with the full wiring front end
/// confined to the runtime's implementation.
hgraph::WiringPortRef dictionary_keys(const hgraph::WiringPortRef& dictionary);

/// SET-1, TIME-10: the keys as a set that publishes its changes of membership
/// alone. Where `dictionary` can come to be another one, hgraph's projection
/// samples its reader at the change, so the set is a node's own.
hgraph::WiringPortRef published_keys(hgraph::Wiring& wiring, const hgraph::WiringPortRef& dictionary);

/// SET-3: the members of `a` that `b` has not, as a set of its own. An input that
/// is not valid has no members. The first wake publishes, even an empty set, and
/// a later one only a change of membership.
hgraph::WiringPortRef set_difference(hgraph::Wiring& wiring, const hgraph::WiringPortRef& a,
                                     const hgraph::WiringPortRef& b);

/// Whether `dictionary` is the whole output of the node that writes it, which
/// is the same dictionary, with the same entries, for as long as its node lives.
bool owned_dictionary(const hgraph::WiringPortRef& dictionary);
} // namespace key_sets_detail

namespace keyed_detail {
/// Whether `S` is the temporal form of a dictionary.
template <class S>
struct is_dictionary_form : std::false_type {};
template <class K, class V>
struct is_dictionary_form<hgraph::TSD<K, V>> : std::true_type {};

/// The names of the nodes that give a map's result, a copy of a dictionary and
/// a copy of what has a dictionary in it.
inline constexpr auto published_map_entries_name = "hgl.map_published_entries";
inline constexpr auto dictionary_result_name = "hgl.dictionary_result";
inline constexpr auto parts_result_name = "hgl.parts_result";

/// Bring `target`, a struct, a tuple or a list, in step with `source`, the keys
/// of the dictionaries in it included (SET-1). `whole` is where an earlier
/// evaluation tells nothing of what `target` holds: at the first one.
void forward_parts(const hgraph::TSOutputView& target, const hgraph::TSInputView& source, bool whole);

/// [`drop_left_keys`] of each dictionary in `target`, at any depth.
void drop_left_parts(const hgraph::TSOutputView& target);

/// Where `target` is a row of an enclosing map and has not ticked, its keys may
/// have changed. Wake that map, which holds a copy of the row (SET-1).
void pass_keys_on(const hgraph::TSOutputView& target);

} // namespace keyed_detail

/// END-10: follow the selected split entry for the lifetime of the child.
template <class V>
hgraph::Port<V> split_reference(hgraph::Wiring& wiring, hgraph::Port<hgraph::TS<hgraph::TimeSeriesReference>> entry) {
    return ::hglrt::shared_node<key_sets_detail::SplitReference<V>>(wiring, entry).template as<V>();
}

// MAP-7, MAP-8, END-6, END-10. A stop can precede the map's next
// gather. Retain this reader's own clock unless its binding changed.
template <bool Reference, class Input>
struct StopSample {
    using schema = typename Input::schema;
    const Input& sample;
    bool replaced = false;
    std::optional<hgraph::TSInputView> entry{};

    bool valid() const {
        return replaced ? entry && (Reference || entry->valid()) : sample.valid();
    }
    // TIME-5: even a newly arrived value is passive during stop.
    bool active() const { return false; }
    // FN-14: a captured scalar is passed to a value helper as a
    // BoundChild selector. Borrow the selected view only while in stop.
    auto operator()(std::source_location) const requires (!Reference) {
        using View = hgraph::In<"", schema>;
        if (!replaced) return Child<View>{View{sample.base().borrowed_ref()}};
        if (!entry) return Child<View>{};
        return Child<View>{View{entry->borrowed_ref()}};
    }

    bool modified() const { return replaced ? valid() : sample.modified(); }
    auto last_modified_time() const {
        return replaced ? sample.base().evaluation_time() : sample.last_modified_time();
    }
    auto value() const {
        if constexpr (Reference) {
            return replaced ? entry->reference() : sample.value();
        } else {
            using T = std::remove_cvref_t<decltype(sample.value())>;
            return replaced ? entry->value().template checked_as<T>() : sample.value();
        }
    }
};

template <bool Reference, class Input, class Key, class Book, class Prior>
auto stop_sample(const Input& sample, const Key& key, const Book& book, const Prior& prior) {
    StopSample<Reference, Input> read{sample};
    const auto& source = book.base();
    if (!key.valid()) return read;
    const auto wanted = key.base().value();
    if (source.schema()->kind == hgraph::TSTypeKind::TSL) {
        // MAP-7, MAP-9: use the original list even if the host never
        // gathered the new position. A shorter list has no such child.
        const auto index = static_cast<std::size_t>(wanted.template checked_as<hgraph::Int>());
        if (index < source.data_view().indexed_child_count()) {
            read.entry.emplace(source.indexed_child_at(index));
        }
    } else if (source.schema()->kind == hgraph::TSTypeKind::TSD) {
        const auto entries = source.as_dict();
        if (entries.contains(wanted)) read.entry.emplace(entries.at(wanted));
    } else {
        // A whole argument has the scalar key in place of a collection.
        return read;
    }
    if (!read.entry) {
        read.replaced = true;
        return read;
    }
    const auto& previous = prior.base();
    // MAP-7, END-10: the passive book can already have moved while
    // the child is stopping. Its earlier target distinguishes a switch
    // between equal entries from another write to the same entry.
    if (source.sampled_move().prior.valid()) {
        read.replaced = true;
    } else if (previous.schema()->kind == hgraph::TSTypeKind::REF) {
        // Compare this split's latest designation, even when only another
        // reader of it requested a reference. Equal prices can still switch.
        read.replaced = !previous.valid() ||
            !(previous.value().template checked_as<hgraph::TimeSeriesReference>() == read.entry->reference());
    } else {
        read.replaced = read.entry->valid() != sample.valid();
    }
    return read;
}

/// SET-1: the keys of an ordinary dictionary, independent of its values.
template <class K, class V>
set<K> keys_dict_K__V_(const dict<K, V>& dictionary) {
    set<K> result;
    result.reserve(dictionary.size());
    for (const auto& entry : dictionary) {
        result.insert(entry.first);
    }
    return result;
}

/// SET-1: the keys as they change, and not the values.
template <class K, class V>
hgraph::Port<hgraph::TSS<K>> wire_keys_dict_K__V_(
    hgraph::Wiring& wiring,
    hgraph::Port<hgraph::TSD<K, V>> dictionary
) {
    return hgraph::Port<hgraph::TSS<K>>{
        wiring, key_sets_detail::published_keys(wiring, dictionary.erased())
    };
}

/// SET-3: the members `a` has and `b` has not, each the value that `a` holds.
template <class T>
set<T> difference_set_T__set_T_(const set<T>& a, const set<T>& b) {
    set<T> result;
    for (const T& member : a) {
        if (!b.contains(member)) {
            result.insert(member);
        }
    }
    return result;
}

/// SET-3: the difference as either set changes.
template <class T>
hgraph::Port<hgraph::TSS<T>> wire_difference_set_T__set_T_(
    hgraph::Wiring& wiring,
    hgraph::Port<hgraph::TSS<T>> a,
    hgraph::Port<hgraph::TSS<T>> b
) {
    return hgraph::Port<hgraph::TSS<T>>{
        wiring, key_sets_detail::set_difference(wiring, a.erased(), b.erased())
    };
}

} // namespace hglrt
