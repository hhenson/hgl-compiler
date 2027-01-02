// The arrivals of a channel that a native adaptor serves, as deltas (core's
// CSVC-2, CSVC-3, CSVC-11, CSVC-20): what waits for the plain call and for
// `burst`, `Arrivals`, and for `conflate`, `Conflated`. The connector
// (channels.h) holds one of each and calls them with its lock held: here are no
// lock, no bound and no thread. The channels that an adaptor of HGL serves
// (service_channels.h) merge under `conflate` by `Merging` too.
//
// Each takes D, the delta that is offered, and `Schema`, the form of the
// result type whose delta D is, or void where D is its value. D alone does not
// say what its parts are: that of an `atomic<Quote>` is a `Quote`, and a
// `delta<set<str>>` is its own delta.
//
// Two ways of making one arrival of several offers, which share nothing:
//
//   - `Collapsing`: a delta joins the last arrival where the two name no part in
//     common (CSVC-20, item 5). One delta always says what the two say.
//   - `Merging`: under `conflate` every delta merges into the one pending
//     (CSVC-11). One delta does not always say it: a key that is removed and
//     then set again with fewer fields has lost some, and no value is held here
//     to name them. Two do, whose net change is the arrival (END-5): `before`,
//     what was removed, and `after`, what is set. `publish_net` publishes them
//     in one evaluation. What is held grows with the parts that the offers name, and
//     not with the offers.
//
//     A third comes between them where an offer gave a dictionary's entry a value
//     and a later one removed the last part of it. The key stays, with no part set
//     (TYPE-16i), and `after`, which sets none, adds no key (TIME-7). So `between`
//     gives the entry the parts that were removed, each as it last was.
//
// A list that shrinks by a count, `size_modified: -1`, is the exception: where
// the size that the result will have is not known, what such an offer drops is not
// either. Consecutive size-only drops share one step. A delta that no list
// can take stays separate so the run fails on it as it would alone (TYPE-16f).
//
// So is the removal of a struct's field, or of a tuple's position, that holds a
// list which grows. Of one that has no value it takes nothing, and such a list
// keeps its size (TYPE-16h); of any other it takes the size as well. Where the
// deltas do not say which it is, what one names of the field and what another
// removes of it are steps apart. A list delta that removes a position whose
// type can hold such a size also stays in its own step: the preceding changes
// determine whether that position has a value when the removal is applied.
//
// And a removal from a nullable struct, tuple or list that an offer before it set
// (or a resize of a growing list in it that leaves no value): with its last part
// gone it has no value, where a null held before them is one.
//
// Each also holds the tokens that came with the offers (connector.h; CSVC-9,
// item 9), and lets none go itself: the end of a token is the provider's code,
// which may call the connector, and here its lock is held. `give_up` hands over
// those that are due.
#pragma once

#include <hglrt/collections.h>
#include <hglrt/connector.h>
#include <hglrt/endpoints.h>
#include <hglrt/keyed.h>
#include <hglrt/list_endpoints.h>
#include <hglrt/nullables.h>
#include <hglrt/structs.h>
#include <hglrt/values.h>

#include <hgraph/types/generated.h>

#include <algorithm>
#include <cstddef>
#include <cstdint>
#include <deque>
#include <iterator>
#include <limits>
#include <map>
#include <memory>
#include <optional>
#include <source_location>
#include <tuple>
#include <type_traits>
#include <utility>
#include <variant>
#include <vector>

namespace hglrt::channels {

/// A token that is held, and the number of its offer among those accepted: what
/// is let go together goes in that order, whichever instances hold it.
struct HeldToken {
    token with{};
    std::uint64_t offer = 0;
};

namespace detail {

/// `delta<R>` of the form `Schema` of R.
template <class Schema>
using change_of = typename endpoint_read<Schema>::delta_type;

using hglrt::detail::part_of;
using hglrt::detail::removes_part;

/// `change`, the delta of a struct or a tuple, made to remove its `I`-th part
/// too (TYPE-16i).
template <std::size_t I, class D>
void remove_part(D& change) {
    if constexpr (hglrt::detail::is_tuple_delta<D>::value) {
        change.removed.insert(static_cast<i64>(I));
    } else {
        change.removed_.emplace(hglrt::detail::field_name<I, D>);
    }
}

// ---- Collapsing (CSVC-20, item 5) --------------------------------------------

/// Whether a delta of the form `Schema` ever joins another, and where it does
/// `conflict`, whether `later` names a part that `earlier` names, and `join`,
/// which makes `earlier` name what both name. Only the parts of the result type's
/// own are compared, and nothing within one.
template <class Schema>
struct Collapsing {
    static constexpr bool ever = false;
};

/// Whether `any` holds an element of `keys`.
template <class Any, class Keys>
bool holds_one(const Any& any, const Keys& keys) {
    return std::ranges::any_of(keys, [&](const auto& key) { return any.contains(key); });
}

template <class K>
struct Collapsing<hgraph::TSS<K>> {
    static constexpr bool ever = true;
    using D = change_of<hgraph::TSS<K>>;

    static bool conflict(const D& earlier, const D& later) {
        return holds_one(earlier.added, later.added) || holds_one(earlier.added, later.removed) ||
               holds_one(earlier.removed, later.added) || holds_one(earlier.removed, later.removed);
    }
    static void join(D& earlier, D&& later) {
        earlier.added.merge(std::move(later.added));
        earlier.removed.merge(std::move(later.removed));
    }
};

template <class K, class V>
struct Collapsing<hgraph::TSD<K, V>> {
    static constexpr bool ever = true;
    using D = change_of<hgraph::TSD<K, V>>;

    static bool conflict(const D& earlier, const D& later) {
        const auto named = [&](const auto& key) {
            return earlier.updated.contains(key) || earlier.removed.contains(key);
        };
        return std::ranges::any_of(later.updated, [&](const auto& entry) { return named(entry.first); }) ||
               std::ranges::any_of(later.removed, named);
    }
    static void join(D& earlier, D&& later) {
        earlier.updated.merge(std::move(later.updated));
        earlier.removed.merge(std::move(later.removed));
    }
};

/// A `size_modified` names every position.
template <class C, auto N>
struct Collapsing<hgraph::TSL<C, N>> {
    static constexpr bool ever = true;
    using D = change_of<hgraph::TSL<C, N>>;

    static bool conflict(const D& earlier, const D& later) {
        if (earlier.size_modified.has_value() || later.size_modified.has_value()) {
            return names_one(earlier) && names_one(later);
        }
        const auto named = [&](i64 position) {
            return earlier.updated.contains(position) || earlier.removed.contains(position);
        };
        return std::ranges::any_of(later.updated, [&](const auto& entry) { return named(entry.first); }) ||
               std::ranges::any_of(later.removed, named);
    }
    static void join(D& earlier, D&& later) {
        earlier.updated.merge(std::move(later.updated));
        earlier.removed.merge(std::move(later.removed));
        if (later.size_modified.has_value()) {
            earlier.size_modified = later.size_modified;
        }
    }

  private:
    static bool names_one(const D& change) {
        return change.size_modified.has_value() || !change.updated.empty() || !change.removed.empty();
    }
};

/// A struct's, and no tuple's: a field given or removed (TYPE-16i) is named.
template <class S>
    requires(hglrt::detail::bundle<S> && !hglrt::detail::tuple_schema<S>)
struct Collapsing<S> {
    static constexpr bool ever = true;
    using D = change_of<S>;

    static bool conflict(const D& earlier, const D& later) {
        return [&]<std::size_t... I>(std::index_sequence<I...>) {
            return ((names<I>(earlier) && names<I>(later)) || ...);
        }(fields_of);
    }
    static void join(D& earlier, D&& later) {
        const auto take = [](auto& held, auto& given) {
            if (given.has_value()) {
                held = std::move(given);
            }
        };
        [&]<std::size_t... I>(std::index_sequence<I...>) {
            (take(part_of<I>(earlier), part_of<I>(later)), ...);
        }(fields_of);
        earlier.removed_.merge(std::move(later.removed_));
    }

  private:
    template <std::size_t I>
    static bool names(const D& change) {
        return part_of<I>(change).has_value() || removes_part<I>(change);
    }

    static constexpr std::make_index_sequence<hglrt::detail::field_count<S>> fields_of{};
};

// ---- Merging (CSVC-11) ---------------------------------------------------------
//
// What several deltas of one form come to. Each class below has:
//
//   takes_any    whether it merges any delta of its form
//   keeps_size   whether its part can have no value and yet the size of a list
//                that grows, in it or its own (TYPE-16)
//   (fresh)      made for a part that holds nothing before the first delta, as
//                one does that was removed, or for one of which that is not known
//   takes(d)     whether it can merge `d`, asked before `merge`
//   merge(d)     merges `d`, the later
//   before()     the first of the deltas, or none where `after` says all
//   between()    what to publish after it and before `after`, or none: the
//                entries of a dictionary whose key `after` alone does not add
//   lost()       what its parts had as they were last removed, or none. `after`
//                removes them again, so `between` can add a key with it
//   after()      the last, which takes what is held: called last, and once
//   gives()      whether its part has a value after the deltas, whatever it held
//   may_give()   whether its part has a value if it started empty, as after null
//   may_give_after(d) whether `may_give()` still holds after merging `d`, without copying

/// Whether `property`, a delta of a value of `F`, sets a value in a part or
/// explicitly sets a growing list empty (so a later removal could take that value
/// away, leaving an invalid value rather than a held null). Removal-only and
/// positive-size-only list deltas return false so consecutive removals merge.
template <class F, class P>
[[nodiscard]] bool sets_value_within([[maybe_unused]] const P& property) {
    if constexpr (hglrt::detail::is_optional<F>::value && hglrt::detail::is_nullable_delta<P>::value) {
        return !property.value.has_value() || sets_value_within<typename F::value_type>(*property.value);
    } else if constexpr (hglrt::detail::value_with_parts<F> && !std::is_same_v<F, P> &&
                         (hglrt::struct_change<P> || hglrt::detail::is_tuple_delta<P>::value)) {
        if constexpr (hglrt::detail::part_count<F> == 0) {
            return true;
        } else {
            return [&]<std::size_t... I>(std::index_sequence<I...>) {
                return ([&] {
                    using Part = typename hglrt::detail::part_type<I, F>::type;
                    const auto& given = part_of<I>(property);
                    return given.has_value() && sets_value_within<Part>(*given);
                }() || ...);
            }(std::make_index_sequence<hglrt::detail::part_count<F>>{});
        }
    } else if constexpr (hglrt::detail::is_fixed_list<F>::value && hglrt::detail::is_list_delta<P>::value) {
        return std::tuple_size_v<F> == 0 || std::ranges::any_of(property.updated, [](const auto& entry) {
            return sets_value_within<typename F::value_type>(entry.second);
        });
    } else if constexpr (hglrt::detail::is_list<F>::value && hglrt::detail::is_list_delta<P>::value) {
        return property.size_modified == i64{0} || std::ranges::any_of(property.updated, [](const auto& entry) {
            return sets_value_within<typename F::value_type>(entry.second);
        });
    } else {
        return true;
    }
}

/// Whether `property`, a delta of a value of `F` without removals, resizes a
/// growing list to a non-zero length or grows it with an update that sets no part:
/// the only non-removal changes that can turn `may_give()` from true to false.
template <class F, class P>
[[nodiscard]] bool may_empty_list_within([[maybe_unused]] const P& property) {
    if constexpr (hglrt::detail::is_optional<F>::value && hglrt::detail::is_nullable_delta<P>::value) {
        return property.value.has_value() && may_empty_list_within<typename F::value_type>(*property.value);
    } else if constexpr (hglrt::detail::value_with_parts<F> && !std::is_same_v<F, P> &&
                         (hglrt::struct_change<P> || hglrt::detail::is_tuple_delta<P>::value)) {
        if constexpr (hglrt::detail::part_count<F> == 0) {
            return false;
        } else {
            return [&]<std::size_t... I>(std::index_sequence<I...>) {
                return ([&] {
                    using Part = typename hglrt::detail::part_type<I, F>::type;
                    const auto& given = part_of<I>(property);
                    return given.has_value() && may_empty_list_within<Part>(*given);
                }() || ...);
            }(std::make_index_sequence<hglrt::detail::part_count<F>>{});
        }
    } else if constexpr (hglrt::detail::is_fixed_list<F>::value && hglrt::detail::is_list_delta<P>::value) {
        return std::ranges::any_of(property.updated, [](const auto& entry) {
            return may_empty_list_within<typename F::value_type>(entry.second);
        });
    } else if constexpr (hglrt::detail::is_list<F>::value && hglrt::detail::is_list_delta<P>::value) {
        return (property.size_modified.has_value() && *property.size_modified != 0) ||
               std::ranges::any_of(property.updated, [](const auto& entry) {
                   return !hglrt::detail::sets_part<typename F::value_type>(entry.second) ||
                          may_empty_list_within<typename F::value_type>(entry.second);
               });
    } else {
        return false;
    }
}

/// Of a delta that is all that its part then holds: the last.
template <class D>
class Last {
  public:
    static constexpr bool takes_any = true;
    static constexpr bool keeps_size = false;

    explicit Last(bool) {}
    [[nodiscard]] bool takes(const D&) const { return true; }
    void merge(D&& change) { last_.emplace(std::move(change)); }
    [[nodiscard]] std::optional<D> before() const { return std::nullopt; }
    [[nodiscard]] std::optional<D> between() const { return std::nullopt; }
    [[nodiscard]] std::optional<D> lost() const { return std::nullopt; }
    [[nodiscard]] D after() { return *std::move(last_); }
    [[nodiscard]] bool gives() const { return last_.has_value(); }
    [[nodiscard]] bool may_give() const { return gives(); }
    [[nodiscard]] bool may_give_after(const D&) const { return true; }

  private:
    std::optional<D> last_;
};

/// What was said of a dictionary's key, a list's position or a struct's field:
/// whether it was removed at all, and what has been set since, or none where it
/// ends removed or nothing was said.
template <class M>
struct MergedEntry {
    bool removed = false;
    /// Of a struct's or a tuple's list that grows, whether a removal is known to
    /// have left it with no position.
    bool emptied = false;
    std::optional<M> set{};

    void remove() {
        removed = true;
        set.reset();
    }
    template <class D>
    void merge(D&& change, bool fresh) {
        if (!set.has_value()) {
            set.emplace(fresh || removed);
        }
        set->merge(std::forward<D>(change));
    }
    template <class D>
    [[nodiscard]] bool takes(const D& change, bool fresh) const {
        return set.has_value() ? set->takes(change) : M(fresh || removed).takes(change);
    }

    /// The delta of what it tells of.
    using Delta = decltype(std::declval<M&>().after());

    [[nodiscard]] std::optional<Delta> between() const {
        return set.has_value() ? set->between() : std::nullopt;
    }
};

/// The same of a list's position or a struct's field, which also keeps what its
/// last removal took, or what its own parts had lost where no value was left to
/// take: that adds the dictionary key that it is in, and a delta that only removes
/// does not (TIME-7). Each removal reads only what was set since the one before, so a
/// batch that removes the parts one at a time does no more work for it than one that
/// removes them at once.
template <class M>
struct MergedPart : MergedEntry<M> {
    using Delta = typename MergedEntry<M>::Delta;
    std::optional<Delta> taken{};

    void remove() {
        if (this->set.has_value()) {
            auto had = this->set->gives() ? std::nullopt : this->set->lost();
            taken = had.has_value() ? std::move(had) : std::optional<Delta>{this->set->after()};
        }
        MergedEntry<M>::remove();
    }
    /// What was lost of it: all, where it ends removed, or else of its own parts.
    [[nodiscard]] std::optional<Delta> lost() const { return this->set.has_value() ? this->set->lost() : taken; }
};

/// The delta D of a dictionary or a list that updates each of `entries` with what
/// `of` gives for it, or none where it gives nothing for any.
template <class D, class Entries, class Of>
[[nodiscard]] std::optional<D> updates_of(const Entries& entries, const Of& of) {
    D made{};
    for (const auto& [key, entry] : entries) {
        if (auto given = of(entry); given.has_value()) {
            made.updated.emplace(key, *std::move(given));
        }
    }
    return made.updated.empty() ? std::nullopt : std::optional<D>{std::move(made)};
}

/// Whether `given`, a delta of the form `S`, leaves the part or position that `held`
/// tells of as its removal did, with no value (TIME-7). The removal then says it
/// all, also of what `MergedDict::between` gives the part again.
template <class S, class M, class D>
[[nodiscard]] bool stays_removed(const MergedEntry<M>& held, const D& given) {
    return held.removed && !held.set.has_value() &&
           !keyed_detail::gives_entry<S>(given, std::source_location::current());
}

/// Of a struct or a tuple, S its form and each M what its part's deltas come to.
template <class S, class... M>
class MergedParts {
    using D = change_of<S>;
    // The empty tuple's delta is `std::tuple<>` and has no removal property.
    static constexpr bool has_removals = hglrt::struct_change<D> || hglrt::detail::is_tuple_delta<D>::value;

  public:
    // TYPE-16i.4–5: the removal can be invalid even when every child takes any delta.
    static constexpr bool takes_any = !has_removals && (M::takes_any && ...);
    static constexpr bool keeps_size = (M::keeps_size || ...);

    explicit MergedParts(bool fresh) : fresh_(fresh) {}

    /// Repeating the same nested list removals needs one publication (CSVC-11).
    [[nodiscard]] static bool repeats_removals(const D& earlier, const D& later)
        requires has_removals
    {
        if (hglrt::detail::removes_any(earlier) || hglrt::detail::removes_any(later)) {
            return false;
        }
        const auto repeats = []<class Part>(const auto& held, const auto& given) {
            if (!held.has_value() && !given.has_value()) {
                return true;
            }
            if constexpr (requires { Part::repeats_removals(*held, *given); }) {
                return held.has_value() && given.has_value() && Part::repeats_removals(*held, *given);
            }
            return false;
        };
        return [&]<std::size_t... I>(std::index_sequence<I...>) {
            return (part_of<I>(earlier).has_value() || ...) &&
                   (repeats.template operator()<M>(part_of<I>(earlier), part_of<I>(later)) && ...);
        }(all);
    }

    [[nodiscard]] bool takes(const D& change) const {
        if constexpr (has_removals) {
            if (hglrt::detail::has_unknown_removed(change)) {
                return false;
            }
        }
        if constexpr ((M::takes_any && ...)) {
            return true;
        } else {
            const auto taken = [&]<class Part>(const MergedEntry<Part>& held, const auto& given, bool removed) {
                if constexpr (Part::keeps_size) {
                    if (removed && held.set.has_value() && !empties(held)) {
                        return false;
                    }
                    if (given.has_value() && held.removed && !held.emptied) {
                        return false;
                    }
                }
                return !given.has_value() || held.takes(*given, fresh_);
            };
            return [&]<std::size_t... I>(std::index_sequence<I...>) {
                return (taken(std::get<I>(parts_), part_of<I>(change), removes_part<I>(change)) && ...);
            }(all);
        }
    }
    void merge(D&& change) {
        const auto one = [&]<std::size_t I>(std::integral_constant<std::size_t, I>) {
            using Field = typename hglrt::detail::field_of<I, S>::schema;
            auto& held = std::get<I>(parts_);
            auto& given = part_of<I>(change);
            if (removes_part<I>(change)) {
                held.emptied = held.emptied || empties(held);
                held.remove();
            }
            if (given.has_value() && !stays_removed<Field>(held, *given)) {
                held.merge(*std::move(given), fresh_);
            }
        };
        [&]<std::size_t... I>(std::index_sequence<I...>) {
            (one(std::integral_constant<std::size_t, I>{}), ...);
        }(all);
    }
    [[nodiscard]] std::optional<D> before() {
        D made{};
        bool any = false;
        const auto one = [&]<std::size_t I>(std::integral_constant<std::size_t, I>) {
            auto& held = std::get<I>(parts_);
            if (held.emptied) {
                // With no position left, the list has lost what it held and its
                // size, whether or not it had a value.
                if constexpr (requires { part_of<I>(made)->size_modified; }) {
                    part_of<I>(made).emplace().size_modified = 0;
                    any = true;
                }
                return;
            }
            if (!held.set.has_value()) {
                return;
            }
            if (held.removed) {
                remove_part<I>(made);
                any = true;
            } else if (auto first = held.set->before(); first.has_value()) {
                part_of<I>(made) = *std::move(first);
                any = true;
            }
        };
        [&]<std::size_t... I>(std::index_sequence<I...>) {
            (one(std::integral_constant<std::size_t, I>{}), ...);
        }(all);
        return any ? std::optional<D>{std::move(made)} : std::nullopt;
    }
    [[nodiscard]] std::optional<D> between() const {
        return updates([](const auto& held) { return held.between(); });
    }
    [[nodiscard]] std::optional<D> lost() const {
        return updates([](const auto& held) { return held.lost(); });
    }
    [[nodiscard]] D after() {
        D made{};
        const auto one = [&]<std::size_t I>(std::integral_constant<std::size_t, I>) {
            auto& held = std::get<I>(parts_);
            if (held.set.has_value()) {
                part_of<I>(made) = held.set->after();
            } else if (held.removed) {
                remove_part<I>(made);
            }
        };
        [&]<std::size_t... I>(std::index_sequence<I...>) {
            (one(std::integral_constant<std::size_t, I>{}), ...);
        }(all);
        return made;
    }
    [[nodiscard]] bool gives() const {
        if constexpr (sizeof...(M) == 0) {
            return true;
        } else {
            return std::apply(
                [](const auto&... held) { return ((held.set.has_value() && held.set->gives()) || ...); }, parts_);
        }
    }
    [[nodiscard]] bool may_give() const {
        if constexpr (sizeof...(M) == 0) {
            return true;
        } else {
            return std::apply(
                [](const auto&... held) { return ((held.set.has_value() && held.set->may_give()) || ...); }, parts_);
        }
    }
    [[nodiscard]] bool may_give_after([[maybe_unused]] const D& change) const {
        if constexpr (sizeof...(M) == 0) {
            return true;
        } else {
            const auto one = [&]<std::size_t I, class Part>(std::integral_constant<std::size_t, I>,
                                                           const MergedEntry<Part>& held) {
                using Field = typename hglrt::detail::field_of<I, S>::schema;
                const auto& given = part_of<I>(change);
                if (!given.has_value()) {
                    return held.set.has_value() && held.set->may_give();
                }
                if (stays_removed<Field>(held, *given)) {
                    return false;
                }
                return held.set.has_value() ? held.set->may_give_after(*given)
                                            : Part(fresh_ || held.removed).may_give_after(*given);
            };
            return [&]<std::size_t... I>(std::index_sequence<I...>) {
                return (one(std::integral_constant<std::size_t, I>{}, std::get<I>(parts_)) || ...);
            }(all);
        }
    }

  private:
    static constexpr std::index_sequence_for<M...> all{};

    /// The delta that gives each part what `of` gives for it, or none where it gives
    /// nothing for any.
    template <class Of>
    [[nodiscard]] std::optional<D> updates(const Of& of) const {
        D made{};
        bool any = false;
        const auto one = [&]<std::size_t I>(std::integral_constant<std::size_t, I>) {
            if (auto given = of(std::get<I>(parts_)); given.has_value()) {
                part_of<I>(made) = *std::move(given);
                any = true;
            }
        };
        [&]<std::size_t... I>(std::index_sequence<I...>) {
            (one(std::integral_constant<std::size_t, I>{}), ...);
        }(all);
        return any ? std::optional<D>{std::move(made)} : std::nullopt;
    }

    /// Whether the removal of what `held` says of a list that grows leaves it with
    /// no position: it has a value then, which is lost with its size.
    template <class Part>
    [[nodiscard]] static bool empties(const MergedEntry<Part>& held) {
        if constexpr (requires { requires Part::grows; }) {
            return held.set.has_value() && held.set->gives();
        } else {
            return false;
        }
    }

    std::tuple<MergedPart<M>...> parts_{};
    bool fresh_;
};

/// Of a set: the last that was said of each member. One delta says it all, as a
/// member that is removed and added again has lost nothing.
template <class D>
class MergedSet {
  public:
    static constexpr bool takes_any = true;
    static constexpr bool keeps_size = false;

    explicit MergedSet(bool) {}
    [[nodiscard]] bool takes(const D&) const { return true; }
    void merge(D&& change) {
        for (const auto& member : change.removed) {
            net_.added.erase(member);
        }
        for (const auto& member : change.added) {
            net_.removed.erase(member);
        }
        net_.removed.merge(std::move(change.removed));
        net_.added.merge(std::move(change.added));
    }
    [[nodiscard]] std::optional<D> before() const { return std::nullopt; }
    [[nodiscard]] std::optional<D> between() const { return std::nullopt; }
    [[nodiscard]] std::optional<D> lost() const { return std::nullopt; }
    [[nodiscard]] D after() { return std::move(net_); }
    /// A set with no member is a value (TIME-7).
    [[nodiscard]] bool gives() const { return true; }
    [[nodiscard]] bool may_give() const { return true; }
    [[nodiscard]] bool may_give_after(const D&) const { return true; }

  private:
    D net_{};
};

/// Of a dictionary, M what an entry's deltas come to and V the entry's form.
template <class D, class M, class V>
class MergedDict {
  public:
    static constexpr bool takes_any = M::takes_any;
    static constexpr bool keeps_size = false;

    explicit MergedDict(bool fresh) : fresh_(fresh) {}

    [[nodiscard]] static bool repeats_removals(const D& earlier, const D& later)
        requires requires(const typename D::member_delta& delta) {
            M::repeats_removals(delta, delta);
        }
    {
        if (!earlier.removed.empty() || !later.removed.empty() || earlier.updated.empty() ||
            earlier.updated.size() != later.updated.size()) {
            return false;
        }
        for (const auto& [key, held] : earlier.updated) {
            const auto given = later.updated.find(key);
            if (given == later.updated.end() || !M::repeats_removals(held, given->second)) {
                return false;
            }
        }
        return true;
    }

    [[nodiscard]] bool takes(const D& change) const {
        if constexpr (!takes_any) {
            for (const auto& [key, given] : change.updated) {
                const auto held = entries_.find(key);
                if (!(held != entries_.end() ? held->second.takes(given, fresh_) : M(fresh_).takes(given))) {
                    return false;
                }
            }
        }
        return true;
    }
    void merge(D&& change) {
        for (const auto& key : change.removed) {
            entries_[key].remove();
        }
        for (auto& [key, given] : change.updated) {
            entries_[key].merge(std::move(given), fresh_);
        }
    }
    [[nodiscard]] std::optional<D> before() {
        D made{};
        for (auto& [key, entry] : entries_) {
            if (!entry.set.has_value()) {
                continue;
            }
            if (entry.removed) {
                made.removed.insert(key);
            } else if (auto first = entry.set->before(); first.has_value()) {
                made.updated.emplace(key, *std::move(first));
            }
        }
        return made.removed.empty() && made.updated.empty() ? std::nullopt : std::optional<D>{std::move(made)};
    }
    [[nodiscard]] std::optional<D> between() const {
        return updates_of<D>(entries_, [](const Entry& entry) -> std::optional<Member> {
            if constexpr (hglrt::detail::staged_parts<V>) {
                // The key was added where the entry had a value, whatever is left of it.
                if (entry.set.has_value()) {
                    if (auto had = entry.set->lost();
                        had.has_value() && adds_key(*had) && !adds_key(come_to(entry))) {
                        return had;
                    }
                }
            }
            return entry.between();
        });
    }
    /// A dictionary is a value whatever it loses, and so adds the key that it is in.
    [[nodiscard]] std::optional<D> lost() const { return std::nullopt; }
    [[nodiscard]] D after() {
        D made{};
        for (auto& [key, entry] : entries_) {
            if (entry.set.has_value()) {
                made.updated.emplace(key, entry.set->after());
            } else {
                made.removed.insert(key);
            }
        }
        return made;
    }
    /// A dictionary with no key is a value (TIME-7).
    [[nodiscard]] bool gives() const { return true; }
    [[nodiscard]] bool may_give() const { return true; }
    [[nodiscard]] bool may_give_after(const D&) const { return true; }

  private:
    using Key = typename decltype(D::removed)::value_type;
    using Member = typename D::member_delta;
    using Entry = MergedEntry<M>;

    /// What is set of `entry`, as one delta. `after` takes what it says, so it is
    /// asked of a copy.
    [[nodiscard]] static Member come_to(const Entry& entry) {
        M copy = *entry.set;
        return copy.after();
    }
    /// Whether the publication of `change` adds a key that is absent (TIME-7).
    [[nodiscard]] static bool adds_key(const Member& change) {
        return keyed_detail::gives_entry<V>(change, std::source_location::current());
    }

    dict<Key, Entry> entries_{};
    bool fresh_;
};

/// Of a list, M what a position's deltas come to, C the position's form, and
/// `Shape` the list's (`list_schema`). A growing one has a size, which is known from the first
/// delta that gives one, and from the start of one that held nothing.
template <class D, class M, class C, class Shape>
class MergedList {
  public:
    static constexpr bool takes_any = false;
    static constexpr bool grows = Shape::growing;
    static constexpr bool keeps_size = grows || M::keeps_size;

    explicit MergedList(bool fresh) : fresh_(fresh) {
        if (Shape::growing && fresh) {
            size_ = least_ = 0;
        }
    }

    /// Not a position outside the list, nor a size that a fixed list has not,
    /// each of which fails where it is published (TYPE-16f), nor a count to drop
    /// from a size that is not known.
    [[nodiscard]] bool takes(const D& change) const {
        const bool below = (!change.updated.empty() && change.updated.begin()->first < 0) ||
                           (!change.removed.empty() && *change.removed.begin() < 0);
        if (below) {
            return false;
        }
        const auto within = [](const auto& positions, i64 last, std::size_t size) {
            return positions.empty() || static_cast<std::uint64_t>(last) < size;
        };
        const i64 updated = change.updated.empty() ? 0 : change.updated.rbegin()->first;
        if constexpr (Shape::growing) {
            if (change.size_modified.has_value()) {
                if (*change.size_modified < 0 && !size_.has_value()) {
                    return false;
                }
                if (!within(change.updated, updated, hglrt::detail::list_size_after(size_.value_or(0), change))) {
                    return false;
                }
            }
        } else {
            const i64 removed = change.removed.empty() ? 0 : *change.removed.rbegin();
            if (!within(change.updated, updated, Shape::size) || !within(change.removed, removed, Shape::size) ||
                (change.size_modified.has_value() && *change.size_modified != static_cast<i64>(Shape::size))) {
                return false;
            }
        }
        if constexpr (M::keeps_size) {
            // Publish the removal in order (CSVC-11). An invalid position can
            // still hold a list's size, including within a tuple (TYPE-16h.6).
            if (!change.removed.empty()) {
                return false;
            }
        }
        if constexpr (!M::takes_any) {
            for (const auto& [position, given] : change.updated) {
                const auto held = entries_.find(position);
                const bool fresh = dropped(position);
                if (!(held != entries_.end() ? held->second.takes(given, fresh) : M(fresh).takes(given))) {
                    return false;
                }
            }
        }
        return true;
    }

    /// CSVC-11: combine adjacent steps that need the size or values at publication.
    static bool merge_standalone(D& earlier, D& later)
        requires (grows || M::keeps_size)
    {
        if constexpr (grows) {
            // TYPE-16e.3: each drop stops at zero. Saturate before adding so
            // even the largest pair of counts cannot overflow.
            const auto drop = [](const D& change) {
                return change.size_modified.value_or(0) < 0 && change.updated.empty() && change.removed.empty();
            };
            if (drop(earlier) && drop(later)) {
                constexpr i64 least = std::numeric_limits<i64>::min();
                const i64 first = *earlier.size_modified;
                const i64 second = *later.size_modified;
                earlier.size_modified = first < least - second ? least : first + second;
                return true;
            }
        }
        if constexpr (M::keeps_size) {
            // TYPE-16h.6: with no intervening update or resize, remove each position once.
            if (valid_removals_only(earlier) && valid_removals_only(later)) {
                earlier.removed.merge(later.removed);
                return true;
            }
        }
        return false;
    }

    [[nodiscard]] static bool repeats_removals(const D& earlier, const D& later)
        requires M::keeps_size
    {
        return valid_removals_only(earlier) && valid_removals_only(later) && earlier.removed == later.removed;
    }

    void merge(D&& change) {
        if constexpr (Shape::growing) {
            if (change.size_modified.has_value()) {
                resize(hglrt::detail::list_size_after(size_.value_or(0), change));
            }
        }
        for (const i64 position : change.removed) {
            if (size_.has_value() && static_cast<std::uint64_t>(position) >= *size_) {
                continue;
            }
            entries_[position].remove();
        }
        for (auto& [position, given] : change.updated) {
            Entry& entry = entries_[position];
            if constexpr (!Shape::growing) {
                // An update of one that grows can also extend it.
                if (stays_removed<C>(entry, given)) {
                    continue;
                }
            }
            entry.merge(std::move(given), dropped(position));
        }
        if constexpr (Shape::growing) {
            if (!change.updated.empty()) {
                const i64 last = change.updated.rbegin()->first;
                if (size_.has_value()) {
                    size_ = std::max(*size_, static_cast<std::size_t>(last) + 1);
                } else if (!grown_.has_value() || last > *grown_) {
                    grown_ = last;
                }
            }
        }
    }

    [[nodiscard]] std::optional<D> before() {
        D made{};
        if (size_ != least_) {
            made.size_modified = static_cast<i64>(*least_);
        }
        for (auto& [position, entry] : entries_) {
            if (dropped(position)) {
                break;
            }
            if (!entry.set.has_value()) {
                // The list grew to hold it, and `after` only removes it.
                if (grown_ == position) {
                    made.updated.emplace(position, *std::move(entry.taken));
                }
            } else if (entry.removed) {
                made.removed.insert(position);
            } else if (auto first = entry.set->before(); first.has_value()) {
                made.updated.emplace(position, *std::move(first));
            }
        }
        const bool none = !made.size_modified.has_value() && made.updated.empty() && made.removed.empty();
        return none ? std::nullopt : std::optional<D>{std::move(made)};
    }

    [[nodiscard]] std::optional<D> between() const {
        return updates_of<D>(entries_, [](const Entry& entry) { return entry.between(); });
    }
    /// One that grows keeps the size that it came to, which `before` or `after` gives
    /// and which adds a key itself (TYPE-16).
    [[nodiscard]] std::optional<D> lost() const {
        if constexpr (Shape::growing) {
            return std::nullopt;
        } else {
            return updates_of<D>(entries_, [](const Entry& entry) { return entry.lost(); });
        }
    }
    [[nodiscard]] D after() {
        D made{};
        if (size_.has_value()) {
            made.size_modified = static_cast<i64>(*size_);
        }
        for (auto& [position, entry] : entries_) {
            if (entry.set.has_value()) {
                made.updated.emplace(position, entry.set->after());
            } else {
                made.removed.insert(position);
            }
        }
        return made;
    }
    /// A list with no position is a value, and one with positions has one where a
    /// position does (TYPE-16).
    [[nodiscard]] bool gives() const {
        if constexpr (!Shape::growing && Shape::size == 0) {
            return true;
        } else {
            return size_ == std::size_t{0} || std::ranges::any_of(entries_, [](const auto& entry) {
                       return entry.second.set.has_value() && entry.second.set->gives();
                   });
        }
    }
    /// Whether the merged deltas give a value if the list started empty (as after
    /// a null): an unresized growing list with no grown position stays empty and valid.
    [[nodiscard]] bool may_give() const {
        if constexpr (!Shape::growing && Shape::size == 0) {
            return true;
        } else {
            if constexpr (Shape::growing) {
                if ((!size_.has_value() && !grown_.has_value()) || size_ == std::size_t{0}) {
                    return true;
                }
            }
            return std::ranges::any_of(entries_, [](const auto& entry) {
                return entry.second.set.has_value() && entry.second.set->may_give();
            });
        }
    }
    /// Whether `may_give()` still holds after merging `change` (which removes no
    /// part and passed `takes`), inspecting only affected positions without copying.
    [[nodiscard]] bool may_give_after([[maybe_unused]] const D& change) const {
        if constexpr (!Shape::growing && Shape::size == 0) {
            return true;
        } else {
            const auto gives_position = [&](i64 position, const typename D::member_delta& given) {
                const auto held = entries_.find(position);
                if (held != entries_.end() && held->second.set.has_value()) {
                    return held->second.set->may_give_after(given);
                }
                if constexpr (!Shape::growing) {
                    if (held != entries_.end() && stays_removed<C>(held->second, given)) {
                        return false;
                    }
                }
                const bool fresh = dropped(position) || (held != entries_.end() && held->second.removed);
                return M(fresh).may_give_after(given);
            };
            if constexpr (Shape::growing) {
                if (change.size_modified.has_value()) {
                    const std::size_t after_size = hglrt::detail::list_size_after(size_.value_or(0), change);
                    if (after_size == 0) {
                        return true;
                    }
                    for (const auto& [position, given] : change.updated) {
                        if (gives_position(position, given)) {
                            return true;
                        }
                    }
                    for (const auto& [position, entry] : entries_) {
                        if (static_cast<std::uint64_t>(position) >= after_size) {
                            break;
                        }
                        if (!change.updated.contains(position) && entry.set.has_value() && entry.set->may_give()) {
                            return true;
                        }
                    }
                    return false;
                }
                if (change.updated.empty()) {
                    return may_give();
                }
            }
            for (const auto& [position, given] : change.updated) {
                if (gives_position(position, given)) {
                    return true;
                }
            }
            for (const auto& [position, entry] : entries_) {
                if (!change.updated.contains(position) && entry.set.has_value() && entry.set->may_give()) {
                    return true;
                }
            }
            return false;
        }
    }

  private:
    using Entry = MergedPart<M>;

    [[nodiscard]] static bool valid_removals_only(const D& change) {
        if (change.size_modified.has_value() || !change.updated.empty() || change.removed.empty() ||
            *change.removed.begin() < 0) {
            return false;
        }
        if constexpr (Shape::growing) {
            // A nonnegative position outside a growing list is ignored.
            return true;
        } else {
            return static_cast<std::uint64_t>(*change.removed.rbegin()) < Shape::size;
        }
    }

    /// Whether what the position held before the first delta is gone, by the
    /// size the list then had.
    [[nodiscard]] bool dropped(i64 position) const {
        return fresh_ || (least_.has_value() && static_cast<std::uint64_t>(position) >= *least_);
    }

    void resize(std::size_t size) {
        size_ = size;
        least_ = std::min(least_.value_or(size), size);
        entries_.erase(entries_.lower_bound(static_cast<i64>(size)), entries_.end());
        grown_.reset();
    }

    std::map<i64, Entry> entries_{};
    /// The size now and the least since the first delta, where they are known.
    std::optional<std::size_t> size_{};
    std::optional<std::size_t> least_{};
    /// The last position set while the size is not known, which the list grew to
    /// hold.
    std::optional<i64> grown_{};
    bool fresh_;
};

/// Of a `V?` with parts, D its delta and M what V's come to: whether it was
/// null, and what was set since. A null leaves nothing of what came before it.
template <class T, class D, class M>
class MergedNullable {
  public:
    static constexpr bool takes_any = false;
    static constexpr bool keeps_size = M::keeps_size;

    explicit MergedNullable(bool fresh) : fresh_(fresh) {}

    /// CSVC-11: forward standalone drop and removal coalescing to the payload.
    static bool merge_standalone(D& earlier, D& later)
        requires requires(typename D::delta_type& first, typename D::delta_type& second) {
            M::merge_standalone(first, second);
        }
    {
        return earlier.value.has_value() && later.value.has_value() &&
               M::merge_standalone(*earlier.value, *later.value);
    }

    [[nodiscard]] static bool repeats_removals(const D& earlier, const D& later)
        requires requires(const typename D::delta_type& first, const typename D::delta_type& second) {
            M::repeats_removals(first, second);
        }
    {
        return earlier.value.has_value() && later.value.has_value() &&
               M::repeats_removals(*earlier.value, *later.value);
    }

    [[nodiscard]] bool takes(const D& change) const {
        if (!change.value.has_value()) {
            return true;
        }
        // A removal can take all that the offers before it set. V then has no value,
        // and no null either, though one was held as the first of them came: a
        // merged delta would leave that null. So it goes on its own. When no earlier
        // offer set a value, consecutive removals can still merge (CSVC-11).
        if (set_part_ && hglrt::detail::removes_part_within<T>(*change.value)) {
            return false;
        }
        if (!(set_.has_value() ? set_->takes(*change.value) : M(fresh_ || null_).takes(*change.value))) {
            return false;
        }
        // A growing list resized or grown to a positive length can likewise leave V
        // invalid where an earlier offer would have cleared null (CSVC-11, TIME-7).
        if constexpr (M::keeps_size) {
            if (set_.has_value() && may_empty_list_within<T>(*change.value) && set_->may_give() &&
                !set_->may_give_after(*change.value)) {
                return false;
            }
        }
        return true;
    }
    void merge(D&& change) {
        if (!change.value.has_value()) {
            null_ = true;
            set_.reset();
            set_part_ = false;
            return;
        }
        if (!set_.has_value()) {
            // A null that a delta sets no part of stays (TIME-7), and has nothing
            // to lose (TYPE-16h).
            if (null_ && !hglrt::detail::sets_part<T>(*change.value)) {
                return;
            }
            set_.emplace(fresh_ || null_);
        }
        set_part_ = set_part_ || sets_value_within<T>(*change.value);
        set_->merge(*std::move(change.value));
    }
    [[nodiscard]] std::optional<D> before() {
        if (!set_.has_value()) {
            return std::nullopt;
        }
        if (null_) {
            return D{};
        }
        auto first = set_->before();
        return first.has_value() ? std::optional<D>{D{*std::move(first)}} : std::nullopt;
    }
    [[nodiscard]] std::optional<D> between() const {
        if (!set_.has_value()) {
            return std::nullopt;
        }
        auto given = set_->between();
        return given.has_value() ? std::optional<D>{D{*std::move(given)}} : std::nullopt;
    }
    /// Nothing: `takes` refuses a removal from what was set.
    [[nodiscard]] std::optional<D> lost() const { return std::nullopt; }
    [[nodiscard]] D after() { return set_.has_value() ? D{set_->after()} : D{}; }
    /// A null is a value.
    [[nodiscard]] bool gives() const { return null_ || (set_.has_value() && set_->gives()); }
    [[nodiscard]] bool may_give() const { return null_ || (set_.has_value() && set_->may_give()); }
    [[nodiscard]] bool may_give_after(const D& change) const {
        if (!change.value.has_value()) {
            return true;
        }
        if (set_.has_value()) {
            return set_->may_give_after(*change.value);
        }
        if (null_ && !hglrt::detail::sets_part<T>(*change.value)) {
            return true;
        }
        return M(fresh_ || null_).may_give_after(*change.value);
    }

  private:
    /// Whether it had no value before the first delta, as after a removal.
    bool fresh_;
    bool null_ = false;
    /// Whether an offer since the last null set a part or emptied a growing list.
    bool set_part_ = false;
    std::optional<M> set_{};
};

/// What the deltas of the form `Schema` come to.
template <class Schema>
struct merged_of;
template <class Schema>
using merged_of_t = typename merged_of<Schema>::type;

template <class T>
struct merged_of<hgraph::TS<T>> {
    using type = Last<change_of<hgraph::TS<T>>>;
};
template <class S>
struct merged_of<null_or<S>> {
    using type = MergedNullable<schema_value_t<S>, change_of<null_or<S>>, merged_of_t<S>>;
};
template <class K>
struct merged_of<hgraph::TSS<K>> {
    using type = MergedSet<change_of<hgraph::TSS<K>>>;
};
template <class K, class V>
struct merged_of<hgraph::TSD<K, V>> {
    using type = MergedDict<change_of<hgraph::TSD<K, V>>, merged_of_t<V>, V>;
};
template <class C, auto N>
struct merged_of<hgraph::TSL<C, N>> {
    using type =
        MergedList<change_of<hgraph::TSL<C, N>>, merged_of_t<C>, C,
                   hglrt::detail::list_schema<hgraph::TSL<C, N>>>;
};
template <class S>
    requires hglrt::detail::bundle<S>
struct merged_of<S> {
  private:
    template <std::size_t... I>
    static auto parts(std::index_sequence<I...>)
        -> std::type_identity<
            MergedParts<S, merged_of_t<typename hglrt::detail::field_of<I, S>::schema>...>>;

  public:
    using type = typename decltype(parts(std::make_index_sequence<hglrt::detail::field_count<S>>{}))::type;
};

/// The same of what is offered as D: the last where D is its value.
template <class D, class Schema>
struct merged_offers : merged_of<Schema> {};
template <class D>
struct merged_offers<D, void> {
    using type = Last<D>;
};

/// Every offer that has merged into one arrival, as the deltas to publish in
/// order.
template <class D, class Schema>
class Merging {
    using Merged = typename merged_offers<D, Schema>::type;

  public:
    [[nodiscard]] bool empty() const noexcept { return steps_.empty(); }
    /// How many steps it holds: one, but for the offers that merge with no other.
    [[nodiscard]] std::size_t size() const noexcept { return steps_.size(); }

    /// Merges `delta`, the later.
    void merge(D&& delta) {
        if (!steps_.empty()) {
            Step& last = steps_.back();
            // Keep a separate step when the offer cannot merge.
            if (D* alone = std::get_if<D>(&last); alone != nullptr) {
                if constexpr (requires { Merged::merge_standalone(*alone, delta); }) {
                    if (Merged::merge_standalone(*alone, delta)) {
                        return;
                    }
                } else if constexpr (requires { Merged::repeats_removals(*alone, delta); }) {
                    if (Merged::repeats_removals(*alone, delta)) {
                        return;
                    }
                }
                if (Merged merged(false); merged.takes(*alone)) {
                    merged.merge(std::move(*alone));
                    last.template emplace<Merged>(std::move(merged));
                }
            }
            if (Merged* merged = std::get_if<Merged>(&last); merged != nullptr && merged->takes(delta)) {
                merged->merge(std::move(delta));
                return;
            }
        }
        steps_.emplace_back(std::in_place_type<D>, std::move(delta));
    }

    /// The deltas, which it then holds no longer.
    [[nodiscard]] std::vector<D> take() {
        std::vector<D> taken;
        for (Step& step : steps_) {
            if (D* alone = std::get_if<D>(&step); alone != nullptr) {
                taken.push_back(std::move(*alone));
                continue;
            }
            Merged& merged = std::get<Merged>(step);
            if (auto first = merged.before(); first.has_value()) {
                taken.push_back(*std::move(first));
            }
            if (auto given = merged.between(); given.has_value()) {
                taken.push_back(*std::move(given));
            }
            taken.push_back(merged.after());
        }
        steps_.clear();
        return taken;
    }

  private:
    using Step = std::variant<D, Merged>;
    std::vector<Step> steps_{};
};

/// Whether `with` is a token. One that points at nothing may own what runs code
/// as it ends, as `token(nullptr, end)` does.
inline bool given(const token& with) noexcept { return with.use_count() != 0; }

/// Moves every token of `from` to the end of `to`, or none where that throws.
template <class Tokens>
void move_tokens(Tokens& from, std::vector<HeldToken>& to) {
    to.insert(to.end(), std::make_move_iterator(from.begin()), std::make_move_iterator(from.end()));
    from.clear();
}

} // namespace detail

// Whoever offers owns a token until it is held. So `push` takes it by reference,
// and leaves it there where it throws: the end of a token may call the connector,
// and an exception unwinds these functions with the instance's lock held.

/// What waits for the plain call and for `burst`, the earliest first.
template <class D, class Schema = void>
class Arrivals {
  public:
    [[nodiscard]] bool empty() const noexcept { return pending_.empty(); }
    [[nodiscard]] std::size_t size() const noexcept { return pending_.size(); }
    /// How many of the first a cycle under way may take.
    [[nodiscard]] std::size_t fixed() const noexcept { return fixed_; }

    /// Holds an accepted offer. It joins the last arrival where that was not
    /// pending as the cycle under way began and the two do not conflict, and is
    /// an arrival of its own otherwise (CSVC-20, items 5 and 6). The arrival
    /// holds `with`, where it is given, beside those it has, as the token of the
    /// offer of that number.
    void push(D&& delta, token& with, std::uint64_t offer) {
        const bool holds = detail::given(with);
        if (holds) {
            // Its place comes first, as nothing may throw once the delta is in.
            tokens_.emplace_back();
        }
        try {
            if (!joined(delta)) {
                pending_.push_back(Arrival{std::move(delta), 0});
            }
        } catch (...) {
            if (holds) {
                tokens_.pop_back();
            }
            throw;
        }
        if (holds) {
            tokens_.back() = HeldToken{std::move(with), offer};
            ++pending_.back().tokens;
        }
    }

    /// The same of an offer that comes with no token.
    void push(D&& delta) {
        token none;
        push(std::move(delta), none, 0);
    }

    /// Takes the earliest, which the cycle under way may take. Its tokens are
    /// due when that cycle has ended.
    [[nodiscard]] D pop() {
        Arrival& first = pending_.front();
        D taken = std::move(first.delta);
        for (; first.tokens > 0; --first.tokens) {
            due_.push_back(std::move(tokens_.front()));
            tokens_.pop_front();
        }
        pending_.pop_front();
        --fixed_;
        return taken;
    }

    /// Drops all that is pending, whose tokens are due.
    void drop() {
        pending_.clear();
        fixed_ = 0;
        detail::move_tokens(tokens_, due_);
    }

    /// Moves the tokens that are due to `to`.
    void give_up(std::vector<HeldToken>& to) { detail::move_tokens(due_, to); }

    /// A cycle begins, which may take what is pending, and ends.
    void begin_cycle() noexcept { fixed_ = pending_.size(); }
    void end_cycle() noexcept { fixed_ = 0; }

  private:
    /// An arrival, and how many tokens it holds.
    struct Arrival {
        D delta;
        std::size_t tokens;
    };

    /// Whether `delta` joined the last arrival, which then has moved from it.
    bool joined(D& delta) {
        if constexpr (detail::Collapsing<Schema>::ever) {
            if (pending_.size() > fixed_ && !detail::Collapsing<Schema>::conflict(pending_.back().delta, delta)) {
                detail::Collapsing<Schema>::join(pending_.back().delta, std::move(delta));
                return true;
            }
        }
        return false;
    }

    std::deque<Arrival> pending_{};
    /// The tokens of the arrivals pending, in their order.
    std::deque<HeldToken> tokens_{};
    /// Those of the arrivals taken or dropped.
    std::vector<HeldToken> due_{};
    std::size_t fixed_ = 0;
};

/// What waits for `conflate`: one arrival, and beside the candidate of the cycle
/// under way what is accepted until that is taken (CSVC-11). Each of the two
/// holds one token, the last that was given with an offer merged into it, as
/// nothing bounds how many offers do.
template <class D, class Schema = void>
class Conflated {
  public:
    [[nodiscard]] bool empty() const noexcept { return pending_.offers.empty() && beside_.offers.empty(); }

    /// Merges an accepted offer into the one arrival, or beside the candidate.
    /// Where `with` is given, it is held as the token of the offer of that number,
    /// and is then the one that it replaces, to let go now, or none.
    void push(D&& delta, token& with, std::uint64_t offer) {
        Held& held = candidate_ ? beside_ : pending_;
        held.offers.merge(std::move(delta));
        if (detail::given(with)) {
            std::swap(held.last.with, with);
            held.last.offer = offer;
        }
    }

    /// The same of an offer that comes with no token.
    void push(D&& delta) {
        token none;
        push(std::move(delta), none, 0);
    }

    /// Takes the cycle's candidate, where it has one still: the deltas to publish
    /// in order, in one evaluation. Its token is due when that cycle has ended.
    [[nodiscard]] std::vector<D> take() {
        if (!std::exchange(candidate_, false)) {
            return {};
        }
        std::vector<D> taken = pending_.offers.take();
        due(pending_.last);
        std::swap(pending_, beside_);
        return taken;
    }

    /// Drops all that is held, whose tokens are due.
    void drop() {
        for (Held* held : {&pending_, &beside_}) {
            due(held->last);
            *held = Held{};
        }
        candidate_ = false;
    }

    /// Moves the tokens that are due to `to`.
    void give_up(std::vector<HeldToken>& to) { detail::move_tokens(due_, to); }

    /// A cycle begins, whose candidate is what is pending.
    void begin_cycle() noexcept { candidate_ = !pending_.offers.empty(); }
    /// It ends: a candidate not taken merges with what was held beside it.
    void end_cycle() {
        if (std::exchange(candidate_, false)) {
            // Of a `std::vector<bool>` each is a reference to a bit, made as it is read.
            for (auto&& delta : beside_.offers.take()) {
                pending_.offers.merge(D(std::move(delta)));
            }
            if (detail::given(beside_.last.with)) {
                due(pending_.last);
                pending_.last = std::exchange(beside_.last, {});
            }
        }
    }

  private:
    /// Offers that have merged, and the last token given with one of them.
    struct Held {
        detail::Merging<D, Schema> offers{};
        HeldToken last{};
    };

    /// Moves `held`, where it holds a token, to those that are due.
    void due(HeldToken& held) {
        if (detail::given(held.with)) {
            due_.push_back(std::move(held));
        }
    }

    Held pending_{};
    Held beside_{};
    /// The tokens of what was taken or dropped, and those replaced as a cycle
    /// ended.
    std::vector<HeldToken> due_{};
    bool candidate_ = false;
};

/// Publishes to `out`, in one evaluation, the arrival that `changes` say in
/// order, what `Conflated::take` gives. Its net change is what is published, so
/// an entry that is removed and set again as it was is no tick and leaves
/// `last_modified` (CSVC-3, item 3; CSVC-11; END-5). A set and a dictionary of
/// the forms that `KeyedEvaluation` models are settled by it. Any other form is
/// written once for each delta, as a handler that writes it twice does (#2026).
template <class O, class D>
void publish_net(const O& out, const std::vector<D>& changes, std::source_location where) {
    if constexpr (keyed_detail::is_staged_keyed_collection<schema_of<O>>::value) {
        KeyedEvaluation<O>{out}.run([&](auto& staged) {
            for (const D& change : changes) {
                staged.write(change);
            }
        });
    } else {
        for (const D& change : changes) {
            hglrt::publish(out, change, where);
        }
    }
}

} // namespace hglrt::channels
