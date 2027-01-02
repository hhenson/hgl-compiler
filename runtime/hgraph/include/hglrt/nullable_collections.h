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
/// struct, publishes (TYPE-14, TST-9): reuses `NullableWriter` from `traces.h`.
template <class V>
using NullablePublisher = NullableWriter<V>;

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
