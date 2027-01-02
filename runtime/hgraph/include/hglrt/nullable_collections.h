// TYPE-9, TYPE-14: the trace cells of a nullable collection, whose form is null_or
// (endpoints.h). The runtime reads and publishes it in structs.h, and made.h widens
// a connection to it. A cell needs a writer that remembers the collection between
// whole publications (TST-9).
#pragma once

#include <hglrt/keyed.h>
#include <hglrt/list_endpoints.h>
#include <hglrt/structs.h>
#include <hglrt/traces.h>

#include <array>
#include <optional>
#include <type_traits>
#include <utility>
#include <variant>
#include <vector>

namespace hglrt::testing::detail {

/// What each cell of a trace of a nullable collection, or of one of an abstract
/// struct, publishes (TST-9): a null, after which nothing is held, and otherwise
/// what the payload's own cell does from what the earlier cells left.
template <class V>
class NullablePublisher {
  public:
    delta_t<std::optional<V>> operator()(const Cell<std::optional<V>>& cell) {
        if (const auto* change = std::get_if<0>(&cell)) {
            if (!change->value.has_value()) {
                return null();
            }
            static_cast<void>(held_(Cell<V>{std::in_place_index<0>, *change->value}));
            null_ = null_ && !held_.valid();
            return *change;
        }
        const std::optional<V>& value = std::get<1>(cell).value;
        if (!value.has_value()) {
            return null();
        }
        null_ = false;
        return delta_t<std::optional<V>>(held_(Cell<V>{std::in_place_index<1>, Whole<V>{*value}}));
    }

    /// Whether the cells so far leave a value, a null among them (TYPE-15).
    [[nodiscard]] bool valid() const { return null_ || held_.valid(); }
    [[nodiscard]] bool holds() const { return null_ || holds_entry(held_); }

  private:
    delta_t<std::optional<V>> null() {
        held_ = Publisher<V>{};
        null_ = true;
        return {};
    }

    Publisher<V> held_{};
    bool null_ = false;
};

template <class K>
class Publisher<std::optional<set<K>>> : public NullablePublisher<set<K>> {};
template <class K, class V>
class Publisher<std::optional<dict<K, V>>> : public NullablePublisher<dict<K, V>> {};
template <class V>
class Publisher<std::optional<list<V>>> : public NullablePublisher<list<V>> {};

template <class V, std::size_t N>
class Publisher<std::optional<std::array<V, N>>> : public NullablePublisher<std::array<V, N>> {};

/// An abstract struct's, whose declared fields can be collections too (TIME-9a).
template <abstract_value V>
    requires(!std::is_same_v<delta_t<V>, V>)
class Publisher<std::optional<V>> : public NullablePublisher<V> {};

} // namespace hglrt::testing::detail
