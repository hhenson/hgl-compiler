// `bytes` over Abseil's Cord (bytes.h). The one file of the library that includes Abseil. CMakeLists.txt compiles it
// with hidden visibility, as what Abseil's headers define inline is instantiated here.
#include <hglrt/bytes.h>

#include <hgraph/types/primitive_types.h>
#include <hgraph/types/value/binary_codec.h>

#include <absl/strings/cord.h>

#include <algorithm>
#include <atomic>
#include <bit>
#include <cstdint>
#include <cstring>
#include <memory>
#include <mutex>
#include <new>
#include <ostream>

namespace hglrt {

/// The Cord in a `bytes`.
struct bytes::access {
    static absl::Cord& cord(bytes& value) { return *std::launder(reinterpret_cast<absl::Cord*>(value.held_)); }
    static const absl::Cord& cord(const bytes& value) {
        return *std::launder(reinterpret_cast<const absl::Cord*>(value.held_));
    }
    static_assert(sizeof(absl::Cord) == sizeof(held_) && alignof(absl::Cord) <= alignof(bytes));
};

namespace {

/// Up to this size Abseil copies octets into one block of its own, and past about twice of it into several.
constexpr std::size_t copied_by_abseil = 2048;

/// A copy of `octets` in one block.
absl::Cord block_of(std::string_view octets) {
    if (octets.size() <= copied_by_abseil) {
        return absl::Cord{octets};
    }
    auto memory = std::make_unique_for_overwrite<char[]>(octets.size());
    std::memcpy(memory.get(), octets.data(), octets.size());
    const std::string_view block{memory.get(), octets.size()};
    return absl::MakeCordFromExternal(block, [memory = std::move(memory)] {});
}

/// `part`, whose octets are in one block, or a copy where it is at most an eighth of what it would keep.
absl::Cord kept(absl::Cord part) {
    if (part.size() > part.EstimatedMemoryUsage() / 8) {
        return part;
    }
    return block_of(*part.TryFlat());
}

/// The hash of octets given piece by piece, of the words of eight that they make up together, so that the pieces do not
/// matter. It has no seed: Abseil's own differs from run to run.
class octets_hash {
  public:
    void add(std::string_view piece) noexcept {
        if (piece.empty()) {
            return;
        }
        size_ += piece.size();
        if (held_ != 0) {
            const std::size_t taken = std::min(piece.size(), sizeof(word_) - held_);
            std::memcpy(word_ + held_, piece.data(), taken);
            held_ += taken;
            piece.remove_prefix(taken);
            if (held_ < sizeof(word_)) {
                return;
            }
            mix(word_);
            held_ = 0;
        }
        for (; piece.size() >= sizeof(word_); piece.remove_prefix(sizeof(word_))) {
            mix(piece.data());
        }
        if (!piece.empty()) {
            std::memcpy(word_, piece.data(), piece.size());
            held_ = piece.size();
        }
    }

    [[nodiscard]] std::size_t value() noexcept {
        std::memset(word_ + held_, 0, sizeof(word_) - held_);
        mix(word_);
        std::uint64_t mixed = state_ ^ size_;
        mixed = (mixed ^ (mixed >> 30)) * 0xbf58476d1ce4e5b9ULL;
        mixed = (mixed ^ (mixed >> 27)) * 0x94d049bb133111ebULL;
        return mixed ^ (mixed >> 31);
    }

  private:
    void mix(const char* octets) noexcept {
        std::uint64_t word;
        std::memcpy(&word, octets, sizeof(word));
        state_ = std::rotl(state_ ^ (word * 0x9e3779b97f4a7c15ULL), 29) * 0xbf58476d1ce4e5b9ULL;
    }

    std::uint64_t state_ = 0x2545f4914f6cdd1dULL;
    std::uint64_t size_ = 0;
    char word_[sizeof(std::uint64_t)];
    std::size_t held_ = 0;
};

} // namespace

bytes::bytes() noexcept { new (held_) absl::Cord(); }
bytes::bytes(std::string_view octets) { new (held_) absl::Cord(block_of(octets)); }
bytes::bytes(given, std::string&& octets) {
    // A text with much room left over is copied, so that the room is not kept.
    if (octets.size() <= copied_by_abseil || octets.size() < octets.capacity() / 2) {
        new (held_) absl::Cord(block_of(octets));
        return;
    }
    auto text = std::make_unique<std::string>(std::move(octets));
    const std::string_view block{*text};
    new (held_) absl::Cord(absl::MakeCordFromExternal(block, [text = std::move(text)] {}));
}
bytes::bytes(const bytes& other) { new (held_) absl::Cord(access::cord(other)); }
bytes::bytes(bytes&& other) noexcept { new (held_) absl::Cord(std::move(access::cord(other))); }
bytes& bytes::operator=(const bytes& other) {
    access::cord(*this) = access::cord(other);
    return *this;
}
bytes& bytes::operator=(bytes&& other) noexcept {
    if (this != &other) {
        access::cord(*this) = std::move(access::cord(other));
    }
    return *this;
}
bytes::~bytes() { access::cord(*this).~Cord(); }

std::size_t bytes::size() const noexcept { return access::cord(*this).size(); }

void bytes::visit(void (*read)(const void* reader, std::string_view block), const void* reader) const {
    for (const std::string_view block : access::cord(*this).Chunks()) {
        read(reader, block);
    }
}

std::optional<std::string_view> bytes::one_block() const { return access::cord(*this).TryFlat(); }

std::string bytes::text() const { return std::string(access::cord(*this)); }

void bytes::append(const bytes& more) {
    // A count of its own on the blocks, as `more` may be this value.
    access::cord(*this).Append(absl::Cord(access::cord(more)));
}

bytes bytes::slice(std::size_t begin, std::size_t end) const {
    end = std::min(end, size());
    begin = std::min(begin, end);
    absl::Cord rest = access::cord(*this).Subcord(begin, end - begin);
    bytes part;
    if (rest.empty()) {
        return part;
    }
    // Only the first and the last piece can be a part of a block.
    absl::Cord& joined = access::cord(part);
    const std::size_t first = rest.chunk_begin()->size();
    joined = kept(rest.Subcord(0, first));
    rest.RemovePrefix(first);
    if (!rest.empty()) {
        std::size_t last = 0;
        for (const std::string_view block : rest.Chunks()) {
            last = block.size();
        }
        const std::size_t whole = rest.size() - last;
        joined.Append(rest.Subcord(0, whole));
        joined.Append(kept(rest.Subcord(whole, last)));
    }
    return part;
}

std::size_t bytes::hash() const noexcept {
    octets_hash hash;
    for (const std::string_view block : access::cord(*this).Chunks()) {
        hash.add(block);
    }
    return hash.value();
}

bool bytes::equals(const bytes& other) const noexcept { return access::cord(*this) == access::cord(other); }

std::strong_ordering bytes::compared(const bytes& other) const noexcept {
    return access::cord(*this).Compare(access::cord(other)) <=> 0;
}

std::ostream& bytes::written(std::ostream& out) const { return out << hgraph::Bytes{text()}; }

void detail::register_stored_bytes(const hgraph::ValueTypeMetaData* meta) {
    // A reset of hgraph's registry, which only its tests make, forgets what was registered.
    static std::atomic<std::uint64_t> registered{~std::uint64_t{0}};
    static std::mutex registering;
    if (registered.load(std::memory_order_acquire) == hgraph::TypeRegistry::instance().reset_generation()) {
        return;
    }
    // Two threads may be the first: hgraph is told by one of them, and the other waits until it has been.
    const std::lock_guard lock{registering};
    const std::uint64_t generation = hgraph::TypeRegistry::instance().reset_generation();
    if (registered.load(std::memory_order_relaxed) == generation) {
        return;
    }
    hgraph::register_binary_atom(
        meta, {.write =
                   [](const void* value, const void*, std::string& out) {
                       static_cast<const bytes*>(value)->each_block([&](std::string_view block) { out.append(block); });
                   },
               .read =
                   [](void* value, const void*, hgraph::BinaryReader& in) {
                       const std::size_t size = in.remaining();
                       const auto* octets = reinterpret_cast<const char*>(in.take(size));
                       *static_cast<bytes*>(value) = bytes{std::string_view{octets, size}};
                   }});
    registered.store(generation, std::memory_order_release);
}

} // namespace hglrt
