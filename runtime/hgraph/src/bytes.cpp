// `bytes` over Abseil's Cord (bytes.h). The one file of the library that includes Abseil. CMakeLists.txt compiles it
// with hidden visibility, as what Abseil's headers define inline is instantiated here.
#include <hglrt/bytes.h>

#include <hgraph/types/primitive_types.h>
#include <hgraph/types/value/binary_codec.h>

#include <absl/strings/cord.h>
#include <absl/strings/cord_buffer.h>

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

/// What part of a block is short: it is copied, and the block it is in is not kept for it, nor given on with it.
constexpr std::size_t short_share = 8;
/// The most octets that are copied where a longer value shares its blocks: a short part of a full block of Abseil's.
constexpr std::size_t short_part = absl::CordBuffer::kDefaultLimit / short_share;

/// Where this thread is in the making of a constant's value.
constinit thread_local detail::constant_stage making = detail::constant_stage::none;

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

/// Puts the octets of `more` at the end of `block`, which has room for them.
void put(absl::CordBuffer& block, const absl::Cord& more) {
    for (const std::string_view octets : more.Chunks()) {
        std::memcpy(block.data() + block.length(), octets.data(), octets.size());
        block.IncreaseLengthBy(octets.size());
    }
}

/// Puts a copy of `more`, of no more than a full block, after `value`, in a block of its own and of its size.
void append_block(absl::Cord& value, const absl::Cord& more) {
    absl::CordBuffer block = absl::CordBuffer::CreateWithDefaultLimit(more.size());
    put(block, more);
    value.Append(std::move(block));
}

/// The octets of `value` in one block: `value` itself where it is one, and else one copy.
absl::Cord one_block_of(const absl::Cord& value) {
    if (value.TryFlat().has_value()) {
        return value;
    }
    if (value.size() <= absl::CordBuffer::kDefaultLimit) {
        absl::Cord one;
        append_block(one, value);
        return one;
    }
    auto memory = std::make_unique_for_overwrite<char[]>(value.size());
    char* at = memory.get();
    for (const std::string_view block : value.Chunks()) {
        at = std::copy(block.begin(), block.end(), at);
    }
    const std::string_view block{memory.get(), value.size()};
    return absl::MakeCordFromExternal(block, [memory = std::move(memory)] {});
}

/// `part`, whose octets are in one block, or a copy where it is at most an eighth of what it would keep.
absl::Cord kept(absl::Cord part) {
    if (part.size() > part.EstimatedMemoryUsage() / short_share) {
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
bytes::bytes(const bytes& other) {
    const absl::Cord& from = access::cord(other);
    if (detail::constant_kept()) {
        new (held_) absl::Cord(one_block_of(from));
        return;
    }
    if (other.open_ == 0 || other.open_ > short_part) {
        new (held_) absl::Cord(from);
        return;
    }
    // Were the short end shared, the next `+=` could not write on in it, and would begin a block for a few octets.
    const std::size_t whole = from.size() - other.open_;
    new (held_) absl::Cord(from.Subcord(0, whole));
    append_block(access::cord(*this), from.Subcord(whole, other.open_));
}
bytes::bytes(bytes&& other) noexcept {
    new (held_) absl::Cord(std::move(access::cord(other)));
    other.open_ = 0;
}
bytes& bytes::operator=(const bytes& other) {
    if (this != &other) {
        *this = bytes{other};
    }
    return *this;
}
bytes& bytes::operator=(bytes&& other) noexcept {
    if (this != &other) {
        access::cord(*this) = std::move(access::cord(other));
        open_ = 0;
        other.open_ = 0;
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

bool bytes::is_contiguous() const { return making == detail::constant_stage::evaluated || one_block().has_value(); }

bytes bytes::in_one_block() const {
    bytes one;
    access::cord(one) = one_block_of(access::cord(*this));
    return one;
}

std::size_t bytes::memory() const { return sizeof(bytes) - sizeof(held_) + access::cord(*this).EstimatedMemoryUsage(); }

std::uint8_t bytes::octet(std::size_t position) const {
    return static_cast<std::uint8_t>(access::cord(*this)[position]);
}

std::string bytes::text() const { return std::string(access::cord(*this)); }

void bytes::append(const bytes& more) {
    if (more.empty()) {
        return;
    }
    absl::Cord& value = access::cord(*this);
    if (this == &more || more.size() > short_part) {
        // As a copy is given on, so that a short end of `more` stays its own.
        value.Append(std::move(access::cord(bytes{more})));
        open_ = 0;
        return;
    }
    const absl::Cord& octets = access::cord(more);
    // The last block with what it holds, where it is this value's alone and has the room, and else a new one. Each new
    // one has twice the size of the last, up to that of a full block.
    absl::CordBuffer block = value.GetAppendBuffer(2 * std::max(open_, octets.size()), octets.size());
    if (block.length() == 0 && !value.empty() && value.size() <= short_part) {
        // A short value stays one block, which grows.
        block = absl::CordBuffer::CreateWithDefaultLimit(2 * (value.size() + octets.size()));
        put(block, value);
        value.Clear();
    }
    put(block, octets);
    open_ = block.length();
    value.Append(std::move(block));
}

bytes bytes::joined(const bytes& more) const {
    bytes sum;
    absl::Cord& value = access::cord(sum);
    const absl::Cord& first = access::cord(*this);
    const absl::Cord& second = access::cord(more);
    if (first.size() + second.size() <= short_part) {
        absl::CordBuffer block = absl::CordBuffer::CreateWithDefaultLimit(first.size() + second.size());
        put(block, first);
        put(block, second);
        value.Append(std::move(block));
        return sum;
    }
    sum = *this;
    if (second.size() <= short_part) {
        // Abseil would leave room after it for a tenth of the value.
        append_block(value, second);
    } else {
        value.Append(std::move(access::cord(bytes{more})));
    }
    return sum;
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

detail::constant_scope::constant_scope(constant_stage stage) noexcept : before_{making} { making = stage; }
detail::constant_scope::~constant_scope() { making = before_; }
bool detail::constant_kept() noexcept { return making == constant_stage::kept; }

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
