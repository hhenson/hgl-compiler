// `bytes` (TYPE-1): a sequence of octets, a type of this library's own (hgl-compiler#2823).
//
// It holds its octets in one block of memory or in several, which its copies share: a copy counts the blocks and copies
// none of them, and the last reader gives a block back, on whichever thread it is. Where the blocks begin and end is no
// part of the value: equality, order, hash and what is stored are of the octets alone.
//
// Abseil's `absl::Cord` is behind it, in src/bytes.cpp alone. No header of this library names it, so generated code and
// adaptors never see it.
#pragma once

#include <hgraph/types/metadata/type_registry.h>
#include <hgraph/types/static_schema.h>

#include <compare>
#include <concepts>
#include <cstddef>
#include <functional>
#include <iosfwd>
#include <memory>
#include <optional>
#include <string>
#include <string_view>
#include <utility>

namespace hglrt {

/// `bytes` (TYPE-1): a sequence of octets. src/bytes.cpp is compiled with everything else hidden, so the class is
/// marked as exported.
class [[gnu::visibility("default")]] bytes {
  public:
    bytes() noexcept;
    /// A copy of `octets`, in one block.
    explicit bytes(std::string_view octets);
    /// The octets of a text that is given away, in one block. A long text's own memory is kept, and not copied.
    template <std::same_as<std::string> Text>
    explicit bytes(Text&& octets) : bytes{given{}, std::move(octets)} {}
    bytes(const bytes& other);
    bytes(bytes&& other) noexcept;
    bytes& operator=(const bytes& other);
    bytes& operator=(bytes&& other) noexcept;
    ~bytes();

    [[nodiscard]] std::size_t size() const noexcept;
    [[nodiscard]] bool empty() const noexcept { return size() == 0; }

    /// Gives `read` each block in order, as a `std::string_view` that is good while this value is.
    template <class Read>
    void each_block(Read&& read) const {
        // `read` may be a function, whose address is no `const void*`: that of what refers to it is.
        const auto reader = [&read](std::string_view block) { read(block); };
        visit([](const void* given, std::string_view block) {
            (*static_cast<const decltype(reader)*>(given))(block);
        }, std::addressof(reader));
    }
    /// All of the octets where they are in one block, with no copy.
    [[nodiscard]] std::optional<std::string_view> one_block() const;
    /// A copy of the octets.
    [[nodiscard]] std::string text() const;

    /// Puts the octets of `more` after these, sharing its blocks. No copy made before changes.
    void append(const bytes& more);
    /// The octets from `begin` up to `end`, each taken as the size where it is past it. It shares the blocks, but for
    /// an end that is at most an eighth of its block: that is copied, so that a small part keeps no large block.
    [[nodiscard]] bytes slice(std::size_t begin, std::size_t end) const;

    /// The same for equal octets, however they are cut, and in every run.
    [[nodiscard]] std::size_t hash() const noexcept;

    friend bool operator==(const bytes& lhs, const bytes& rhs) noexcept { return lhs.equals(rhs); }
    /// By unsigned octets (TYPE-1).
    friend std::strong_ordering operator<=>(const bytes& lhs, const bytes& rhs) noexcept { return lhs.compared(rhs); }
    /// As hgraph writes its own `Bytes` in a diagnostic.
    friend std::ostream& operator<<(std::ostream& out, const bytes& value) { return value.written(out); }

  private:
    struct given {};
    struct access;

    bytes(given, std::string&& octets);
    void visit(void (*read)(const void* reader, std::string_view block), const void* reader) const;
    [[nodiscard]] bool equals(const bytes& other) const noexcept;
    [[nodiscard]] std::strong_ordering compared(const bytes& other) const noexcept;
    std::ostream& written(std::ostream& out) const;

    /// The `absl::Cord`, whose size and alignment src/bytes.cpp checks.
    alignas(8) std::byte held_[16];
};

namespace detail {
/// Tells hgraph how a `bytes`, whose schema is `meta`, is written in a recording or a checkpoint, once: its octets, as
/// hgraph writes its own `Bytes`.
[[gnu::visibility("default")]] void register_stored_bytes(const hgraph::ValueTypeMetaData* meta);
} // namespace detail

} // namespace hglrt

template <>
struct std::hash<hglrt::bytes> {
    std::size_t operator()(const hglrt::bytes& value) const noexcept { return value.hash(); }
};

/// `bytes` is hgraph's name for its own `Bytes`, and no two scalars have one name.
template <>
struct hgraph::static_schema_detail::scalar_name<hglrt::bytes> {
    static constexpr std::string_view value{"hgl.bytes"};
};

template <>
struct hgraph::scalar_descriptor<hglrt::bytes> {
    [[nodiscard]] static constexpr bool is_concrete() noexcept { return true; }
    [[nodiscard]] static const ValueTypeMetaData* value_meta() {
        const auto* meta = TypeRegistry::instance().register_scalar<hglrt::bytes>(
            static_schema_detail::scalar_name<hglrt::bytes>::value);
        hglrt::detail::register_stored_bytes(meta);
        return meta;
    }
};
