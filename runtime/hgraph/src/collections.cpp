// HGL's sets, dictionaries and structs as values (collections.h).
#include <hglrt/collections.h>

#include <algorithm>
#include <format>

namespace hglrt {

void detail::missing_key(std::source_location where) {
    fail(codes::missing_key, "the dictionary has no member of the key read", where);
}

void detail::no_strangers(const set<str>& removed, std::span<const std::string_view> fields,
                          std::source_location where) {
    for (const str& name : removed) {
        if (std::ranges::find(fields, name) == fields.end()) {
            fail(codes::no_field, std::format("the delta removes `{}`, which is no field of its struct", name), where);
        }
    }
}

} // namespace hglrt
