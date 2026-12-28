// Whether an input holds what a lifted function's argument reads (the
// language's FN-11 and FN-12, core's LIFT-11), as an `expect` line reads
// its inputs (FN-20): `fn_admitted`. Beside it, whether an input holds a
// whole value that a success can be made of (ERR-15): `fn_whole`.
//
// The generated code asks it before a node's `expect` line that reads an
// input. It spans every temporal form, so it sits after them all: a struct's
// and a tuple's (structs.h), a list's (list_endpoints.h), a dictionary's
// (keyed.h) and a window's (windows.h). Only a struct, a tuple, a fixed
// list or a window that is valid and not all valid holds the line back. A
// position of an unsized list that holds no value does not: the line reads
// it as TIME-1's table has it (FN-12), NaN for an `f64`, null for a `T?`,
// and for any other element type the read fails with `value.unset_read`.
#pragma once

#include <hglrt/endpoints.h>
#include <hglrt/keyed.h>
#include <hglrt/list_endpoints.h>
#include <hglrt/structs.h>
#include <hglrt/windows.h>

#include <cstddef>
#include <tuple>
#include <type_traits>
#include <utility>

namespace hglrt {
namespace detail {

/// Whether the schema `S` is a dictionary's, hgraph's `TSD`.
template <class S>
struct dict_schema : std::false_type {};
template <class K, class V>
struct dict_schema<hgraph::TSD<K, V>> : std::true_type {
    /// The schema of an entry.
    using entry = V;
};

/// Whether `S` is a form LIFT-11 asks to be all valid: a struct, a tuple, a
/// fixed list or a window.
template <class S>
constexpr bool held_whole() {
    if constexpr (list_schema<S>::value) {
        return !list_schema<S>::growing;
    } else {
        return bundle<S> || is_window<S>::value;
    }
}

/// Whether an endpoint of the schema `S`, or a child of one however deep,
/// can be a form that `held_whole` names. A scalar, a nullable, a set and
/// a window's values cannot, so their children are not walked.
template <class S>
constexpr bool may_hold_back() {
    if constexpr (held_whole<S>()) {
        return true;
    } else if constexpr (list_schema<S>::value) {
        return may_hold_back<typename list_schema<S>::element>();
    } else if constexpr (dict_schema<S>::value) {
        return may_hold_back<typename dict_schema<S>::entry>();
    } else {
        return false;
    }
}

template <class E>
bool holds_back(const E& view);

/// Whether a child of `view`, a valid endpoint, holds a lifted call back
/// however deep (LIFT-11: "a field, a position, an element of an unsized
/// list and an entry of a dictionary alike").
template <class E>
bool holds_back_below(const E& view) {
    using S = schema_of<E>;
    if constexpr (bundle<S>) {
        return [&]<std::size_t... I>(std::index_sequence<I...>) {
            return (holds_back(child<I>(view)) || ...);
        }(std::make_index_sequence<field_count<S>>{});
    } else if constexpr (list_schema<S>::value) {
        if constexpr (!may_hold_back<typename list_schema<S>::element>()) {
            return false;
        } else {
            const std::size_t size = present(view) ? viewed(view).size() : 0;
            for (std::size_t index = 0; index < size; ++index) {
                if (holds_back(child(view, static_cast<i64>(index)))) {
                    return true;
                }
            }
            return false;
        }
    } else if constexpr (dict_schema<S>::value) {
        if constexpr (!may_hold_back<typename dict_schema<S>::entry>() ||
                      !requires { viewed(view).values(); }) {
            return false;
        } else {
            for (const auto& entry : viewed(view).values()) {
                if (holds_back(entry)) {
                    return true;
                }
            }
            return false;
        }
    } else {
        static_cast<void>(view);
        return false;
    }
}

/// Whether the child endpoint `view` holds a lifted call back (LIFT-11): it
/// is a struct, a tuple, a fixed list or a window that is valid and not all
/// valid, or it is valid and a child of it holds the call back. One that is
/// not valid does not: its parent's own `all_valid` asks it where it must
/// be, and an unsized list's position that holds no value is read as
/// TIME-1's table has it by the read that takes it (FN-12).
template <class E>
bool holds_back(const E& view) {
    using S = schema_of<E>;
    if constexpr (!may_hold_back<S>()) {
        static_cast<void>(view);
        return false;
    } else {
        if (!fn_valid(view)) {
            return false;
        }
        if constexpr (held_whole<S>()) {
            if (!fn_all_valid(view)) {
                return true;
            }
        }
        return holds_back_below(view);
    }
}

} // namespace detail

/// Whether the input `endpoint` holds what a lifted function's argument
/// reads (FN-11, FN-12; core's LIFT-11), as an `expect` line reads its
/// inputs (FN-20): it is valid, all valid where it is a struct, a tuple, a
/// fixed list or a window, and no child of it, however deep, holds the
/// call back (`detail::holds_back`).
template <class E>
bool fn_admitted(const E& endpoint) {
    using S = schema_of<E>;
    if (!fn_valid(endpoint)) {
        return false;
    }
    if constexpr (detail::held_whole<S>()) {
        if (!fn_all_valid(endpoint)) {
            return false;
        }
    }
    if constexpr (detail::may_hold_back<S>()) {
        return !detail::holds_back_below(endpoint);
    } else {
        return true;
    }
}

/// Whether the input `endpoint` holds a whole T, which a success made of it
/// holds (ERR-15): "it is valid and TIME-1 gives a whole value at every
/// depth". A whole read of it then does not fail. It asks more than
/// `fn_admitted`: a position of an unsized list that holds no value, where
/// the table of TIME-1 gives none for it, as for an `i64`, is not whole.
template <class E>
bool fn_whole(const E& endpoint) {
    using S = schema_of<E>;
    if constexpr (detail::bundle<S>) {
        return endpoint_read<S>::complete(endpoint);
    } else if constexpr (detail::list_schema<S>::value || detail::dict_schema<S>::value) {
        return whole<S>::read(endpoint).has_value();
    } else if constexpr (detail::is_window<S>::value) {
        return fn_all_valid(endpoint);
    } else {
        // A scalar, an atomic, a set, and a nullable, whose null is whole.
        return fn_valid(endpoint);
    }
}

} // namespace hglrt
