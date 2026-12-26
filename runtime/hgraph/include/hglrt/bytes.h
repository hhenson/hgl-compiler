// `bytes` (TYPE-1): a sequence of octets, a type of this library's own (hgl-compiler#2823).
//
// It holds its octets in one block of memory or in several, which its copies share: a copy counts the blocks and copies
// none of them, and the last reader gives a block back, on whichever thread it is. Where the blocks begin and end is no
// part of the value: equality, order, hash and what is stored are of the octets alone.
//
// A variable that `+=` writes to (TYPE-1, EXPR-3) keeps the end of its last block to itself while that is short, and
// gives a copy of it on, so that octets which come a few at a time make no chain of tiny blocks (hgl-compiler#2824).
// What fills a block is moved into a buffer of the run's own pool (buffer_pool.h; core's CAP-9, hgl-compiler#2825), so
// a program that fills none takes no memory of it.
//
// `is_contiguous` tells whether the octets are in one block (TYPE-24). The value of a constant is made by
// `constant_value`, which puts each `bytes` in it into one block.
//
// Abseil's `absl::Cord` is behind it, in src/bytes.cpp alone. No header of this library names it, so generated code and
// adaptors never see it.
#pragma once

#include <hgraph/types/metadata/type_registry.h>
#include <hgraph/types/static_schema.h>

#include <compare>
#include <concepts>
#include <cstddef>
#include <cstdint>
#include <functional>
#include <iosfwd>
#include <memory>
#include <optional>
#include <string>
#include <string_view>
#include <utility>

namespace hglrt {

class [[gnu::visibility("default")]] open_buffer;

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
    /// Shares the blocks of `other`, but for a short end that `+=` still writes to: that is copied. The last copy that
    /// `constant_value` makes is in one block.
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
    /// `data.is_contiguous` (TYPE-24, condition 2): whether the octets are in one block. True of any value while the
    /// expression of a constant is evaluated (condition 5).
    [[nodiscard]] bool is_contiguous() const;
    /// The same octets in one block: this value where it is one already, and else one copy of them (core's OPS-16).
    [[nodiscard]] bytes in_one_block() const;
    /// The octet at `position`, which is below `size()`, from 0 to 255, whichever block holds it.
    [[nodiscard]] std::uint8_t octet(std::size_t position) const;
    /// A copy of the octets.
    [[nodiscard]] std::string text() const;
    /// How much memory the value keeps, its shared blocks among it, by Abseil's estimate.
    [[nodiscard]] std::size_t memory() const;

    /// `data += more` (TYPE-1, EXPR-3): puts the octets of `more` after these, at the cost of `more`. No copy made
    /// before changes. A long `more` shares its blocks. A short one is copied into the last block, which starts small
    /// and grows as the value does, up to the size of a buffer of the run's own pool, which then has its octets.
    void append(const bytes& more);
    bytes& operator+=(const bytes& more) {
        append(more);
        return *this;
    }
    /// `lhs + rhs` (core's OPS-1). It shares the blocks of both, but for a short `rhs`, which is copied.
    [[nodiscard]] friend bytes operator+(const bytes& lhs, const bytes& rhs) { return lhs.joined(rhs); }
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
    friend class open_buffer;
    struct given {};
    struct access;

    bytes(given, std::string&& octets);
    void visit(void (*read)(const void* reader, std::string_view block), const void* reader) const;
    [[nodiscard]] bool fill_buffer(const bytes& more);
    [[nodiscard]] bytes joined(const bytes& more) const;
    [[nodiscard]] bool equals(const bytes& other) const noexcept;
    [[nodiscard]] std::strong_ordering compared(const bytes& other) const noexcept;
    std::ostream& written(std::ostream& out) const;

    /// The `absl::Cord`, whose size and alignment src/bytes.cpp checks.
    alignas(8) std::byte held_[16];
    /// How many octets the last block has where `append` made it and may write on in it, and else 0.
    std::size_t open_ = 0;
};

namespace detail {
/// Where this thread is in the making of a constant's value (UNIT-13).
enum class constant_stage {
    none,
    /// Its expression is evaluated: every `bytes` counts as one block (TYPE-24, condition 5).
    evaluated,
    /// Its value is copied to where it is kept: each copy of a `bytes` is one block (condition 3).
    kept,
};

/// Puts this thread at `stage` until it is gone. A constant may read another while it is evaluated, so the stage before
/// comes back.
class [[gnu::visibility("default")]] constant_scope {
  public:
    explicit constant_scope(constant_stage stage) noexcept;
    constant_scope(const constant_scope&) = delete;
    constant_scope& operator=(const constant_scope&) = delete;
    ~constant_scope();

  private:
    constant_stage before_;
};

/// Whether this thread copies the value of a constant to where it is kept.
[[nodiscard, gnu::visibility("default")]] bool constant_kept() noexcept;

/// Tells hgraph how a `bytes`, whose schema is `meta`, is written in a recording or a checkpoint, once: its octets, as
/// hgraph writes its own `Bytes`.
[[gnu::visibility("default")]] void register_stored_bytes(const hgraph::ValueTypeMetaData* meta);
} // namespace detail

/// The value of a constant (UNIT-13), which `make` evaluates: while it does, every `bytes` counts as one block, and
/// each that the value is or holds, at any depth, is put into one (TYPE-24, conditions 3 and 5).
template <class T, class Make>
[[nodiscard]] T constant_value(Make&& make) {
    const T made = [&]() -> T {
        const detail::constant_scope evaluated{detail::constant_stage::evaluated};
        return std::forward<Make>(make)();
    }();
    // A value holds what it is made of, so a copy of it copies each `bytes` in it.
    const detail::constant_scope kept{detail::constant_stage::kept};
    return T(made);
}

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
