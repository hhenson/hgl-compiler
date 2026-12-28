// HGL's sets, dictionaries and structs as values (collections.h).
#include <hglrt/collections.h>

#include <algorithm>
#include <format>

namespace hglrt {

void detail::missing_key(std::source_location where) {
    fail(codes::missing_key, "the dictionary has no member of the key read", where);
}

const str* detail::first_stranger(const set<str>& removed, std::span<const std::string_view> fields) {
    for (const str& name : removed) {
        if (std::ranges::find(fields, name) == fields.end()) {
            return &name;
        }
    }
    return nullptr;
}

const i64* detail::first_stranger(const std::set<i64>& removed, std::size_t positions) {
    for (const i64& position : removed) {
        if (position < 0 || static_cast<std::uint64_t>(position) >= positions) {
            return &position;
        }
    }
    return nullptr;
}

void detail::no_strangers(const set<str>& removed, std::span<const std::string_view> fields,
                          std::source_location where) {
    if (const str* name = first_stranger(removed, fields)) {
        fail(codes::no_field, std::format("the delta removes `{}`, which is no field of its struct", *name), where);
    }
}

void detail::no_strangers(const std::set<i64>& removed, std::size_t positions, std::source_location where) {
    if (const i64* position = first_stranger(removed, positions)) {
        fail(codes::index_out_of_range,
             std::format("the delta removes position {}, and its tuple has {}", *position, positions), where);
    }
}

} // namespace hglrt
