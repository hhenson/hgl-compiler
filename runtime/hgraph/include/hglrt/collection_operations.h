// Core's native collection operations (`hgl/native/collection_operations.hgl`,
// core's collection contract COLL-1 to COLL-5): `len`, `has` of a dictionary
// and of a set, and `remove`.
//
// Each candidate is named by its operator and parameter types as the emitter
// names core's native candidates (`hgl_hgraph`, `names::native_candidate`).
// `remove` takes its collection as a `var` parameter (FN-15), written as a
// reference to the place as `lists.h` does: removing changes the place alone,
// and a value taken from it before the call stays as it was (COLL-4, LIST-3).
#pragma once

#include <hglrt/bytes.h>
#include <hglrt/collections.h>
#include <hglrt/values.h>

#include <array>
#include <cstddef>
#include <string_view>
#include <type_traits>
#include <vector>

namespace hglrt {

/// `len<T>(values: list<T>) -> i64` (COLL-1): the number of entries of a list.
template <class T>
[[nodiscard]] i64 len_list_T_(const std::vector<T>& values) noexcept {
    return static_cast<i64>(values.size());
}

/// `len` of a fixed-size list `list<T, N>` (COLL-1, TYPE-10): its fixed size.
template <class T, std::size_t N>
[[nodiscard]] constexpr i64 len_list_T_(const std::array<T, N>&) noexcept {
    return static_cast<i64>(N);
}

/// `len<T>(values: set<T>) -> i64` (COLL-1): the number of members of a set.
template <class T>
[[nodiscard]] i64 len_set_T_(const set<T>& values) noexcept {
    return static_cast<i64>(values.size());
}

/// `len<K, V>(values: dict<K, V>) -> i64` (COLL-1): the number of keys of a
/// dictionary.
template <class K, class V>
[[nodiscard]] i64 len_dict_K__V_(const dict<K, V>& values) noexcept {
    return static_cast<i64>(values.size());
}

/// `len(values: str) -> i64` (COLL-1, FMT-4): the number of UTF-8 code points
/// (Unicode scalar values), counted as `formatting.h` counts a plain text
/// field for a width.
[[nodiscard]] inline i64 len_str(std::string_view values) noexcept {
    i64 characters = 0;
    for (const char byte : values) {
        // Core strings are valid UTF-8. Only leading bytes start characters.
        if ((static_cast<unsigned char>(byte) & 0xc0) != 0x80) {
            ++characters;
        }
    }
    return characters;
}

/// `len(values: bytes) -> i64` (COLL-1): the number of octets of a `bytes`,
/// across all of its blocks.
[[nodiscard]] inline i64 len_bytes(const bytes& values) noexcept {
    return static_cast<i64>(values.size());
}

/// `has<K, V>(store: dict<K, V>, key: K) -> bool` (COLL-2): whether the
/// dictionary has `key`, including a key whose nullable value holds null.
template <class K, class V>
[[nodiscard]] bool has_dict_K__V__K(const dict<K, V>& store, const std::type_identity_t<K>& key) {
    return store.contains(key);
}

/// `has<T>(store: set<T>, key: T) -> bool` (COLL-3): whether the set has `key`
/// as a member.
template <class T>
[[nodiscard]] bool has_set_T__T(const set<T>& store, const std::type_identity_t<T>& key) {
    return store.contains(key);
}

/// `remove<K, V>(var values: dict<K, V>, key: K)` (COLL-4): removes the entry
/// of `key` from the place `values`; an absent key leaves it unchanged and is
/// no failure.
template <class K, class V>
void remove_dict_K__V__K(dict<K, V>& values, const std::type_identity_t<K>& key) {
    values.erase(key);
}

/// `remove<T>(var values: set<T>, key: T)` (COLL-4): removes the member `key`
/// from the place `values`; an absent member leaves it unchanged and is no
/// failure.
template <class T>
void remove_set_T__T(set<T>& values, const std::type_identity_t<T>& key) {
    values.erase(key);
}

} // namespace hglrt
