// The reads checked when they run (checked.h).
#include <hglrt/checked.h>

#include <cstdint>
#include <format>
#include <utility>

namespace hglrt {

void unset_read(std::string message, std::source_location where) {
    fail(codes::unset_read, std::move(message), where);
}

std::unexpected<error> detail::unset_result(std::string message) {
    return std::unexpected(make_error(std::move(message), std::string{codes::unset_read}));
}

namespace {

/// Report the original subscript or absolute index at its evaluation site.
[[noreturn]] void index_out_of_range(i64 index, std::size_t size, std::source_location where) {
    fail(codes::index_out_of_range, std::format("the index {} is outside a list of {}", index, size),
         where);
}

} // namespace

std::optional<std::size_t> detail::position_in(i64 index, std::size_t size) noexcept {
    if (index < 0) {
        // Move one toward zero before negating so even the lowest i64 is safe.
        const auto offset = static_cast<std::uint64_t>(-(index + 1)) + 1;
        if (offset <= size) {
            return size - static_cast<std::size_t>(offset);
        }
    } else if (static_cast<std::uint64_t>(index) < size) {
        return static_cast<std::size_t>(index);
    }
    return std::nullopt;
}

std::size_t detail::list_position(i64 index, std::size_t size, std::source_location where) {
    if (const auto position = position_in(index, size)) {
        return *position;
    }
    index_out_of_range(index, size, where);
}

void detail::check_absolute_index(i64 index, std::size_t size, std::source_location where) {
    if (index < 0 || static_cast<std::uint64_t>(index) >= size) {
        index_out_of_range(index, size, where);
    }
}

} // namespace hglrt
