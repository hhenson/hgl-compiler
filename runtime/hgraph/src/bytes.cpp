// `bytes` over Abseil's Cord (bytes.h), and how a buffer of a pool becomes one (buffer_pool.h). The one file of the library that includes Abseil. CMakeLists.txt compiles it
// with hidden visibility, as what Abseil's headers define inline is instantiated here.
#include <hglrt/bytes.h>
#include <hglrt/run_pools.h>

#include <hgraph/types/primitive_types.h>
#include <hgraph/types/value/binary_codec.h>

#include <absl/strings/cord.h>
#include <absl/strings/cord_buffer.h>
#include <absl/strings/internal/cord_rep_btree.h>
#include <absl/strings/internal/cord_rep_crc.h>
#include <absl/strings/internal/cord_rep_flat.h>

#include <algorithm>
#include <atomic>
#include <bit>
#include <cstdint>
#include <cstring>
#include <memory>
#include <mutex>
#include <new>
#include <ostream>
#include <stdexcept>
#include <utility>

namespace absl {
ABSL_NAMESPACE_BEGIN

// The vendored Cord's friend gives access to the backing block of a single-chunk Cord.
class CordTestPeer {
  public:
    static std::size_t block_size(const Cord& part) {
        const cord_internal::CordRep* rep = part.contents_.tree();
        if (rep == nullptr) {
            return part.size();
        }
        rep = cord_internal::SkipCrcNode(rep);
        while (rep->IsBtree()) {
            rep = rep->btree()->Edge(cord_internal::CordRepBtree::kFront);
        }
        if (rep->IsSubstring()) {
            rep = rep->substring()->child;
        }
        return rep->IsFlat() ? rep->flat()->Capacity() : rep->length;
    }
};

ABSL_NAMESPACE_END
} // namespace absl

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

/// The most octets that Abseil copies into one block of its own: longer ones it cuts into several.
constexpr std::size_t copied_by_abseil = absl::CordBuffer::kDefaultLimit;

/// What part of a block is short: it is copied, and the block it is in is not kept for it, nor given on with it.
constexpr std::size_t short_share = 8;
/// What part of its memory a text has at least, to be kept and not copied.
constexpr std::size_t filled_share = 2;
/// The size of a full block of a value that `+=` writes: a buffer of the run's own pool.
constexpr std::size_t full_block = pool_settings{}.buffer_size;
/// The most octets that the last block, which `+=` still writes to, has. It is ordinary memory, a block of Abseil's,
/// and what fills it is moved into a buffer of the pool.
constexpr std::size_t open_most = absl::CordBuffer::MaximumPayload(full_block);
/// The most octets that are copied where a longer value shares its blocks: a short part of a full block of Abseil's.
constexpr std::size_t short_part = copied_by_abseil / short_share;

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

/// Copies the octets of `from` to `to`, and gives the end of them there.
char* copied_to(char* to, const absl::Cord& from) {
    for (const std::string_view octets : from.Chunks()) {
        to = std::copy(octets.begin(), octets.end(), to);
    }
    return to;
}

/// Puts a copy of `more`, of no more than a full block of Abseil's, after `value`, in a block of its own and of its
/// size.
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
    if (value.size() <= copied_by_abseil) {
        absl::Cord one;
        append_block(one, value);
        return one;
    }
    auto memory = std::make_unique_for_overwrite<char[]>(value.size());
    (void)copied_to(memory.get(), value);
    const std::string_view block{memory.get(), value.size()};
    return absl::MakeCordFromExternal(block, [memory = std::move(memory)] {});
}

/// `part`, whose octets are in one block, or a copy where it is at most an eighth of that block.
absl::Cord kept(absl::Cord part) {
    if (part.size() > absl::CordTestPeer::block_size(part) / short_share) {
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
    if (octets.size() <= copied_by_abseil || octets.size() < octets.capacity() / filled_share) {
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
    absl::Cord copied = from.Subcord(0, whole);
    append_block(copied, from.Subcord(whole, other.open_));
    new (held_) absl::Cord(std::move(copied));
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
        bytes copied{more};
        value.Append(std::move(access::cord(copied)));
        open_ = 0;
        return;
    }
    if (open_ + more.size() > open_most && fill_buffer(more)) {
        return;
    }
    const absl::Cord& octets = access::cord(more);
    // The last block with what it holds, where it is this value's alone and has the room, and else a new one. Each new
    // one has twice the size of the last, up to that of a full block. Of a size between, Abseil would take the half.
    const std::size_t wanted = 2 * std::max(open_, octets.size());
    // Taking the buffer can remove the last block before Append restores it.
    open_ = 0;
    absl::CordBuffer block = value.GetCustomAppendBuffer(
        full_block, wanted > absl::CordBuffer::kDefaultLimit ? full_block : wanted, octets.size());
    if (block.length() == 0 && !value.empty() && value.size() <= short_part) {
        // A short value stays one block, which grows.
        block = absl::CordBuffer::CreateWithDefaultLimit(2 * (value.size() + octets.size()));
        put(block, value);
        value.Clear();
    }
    put(block, octets);
    const std::size_t length = block.length();
    value.Append(std::move(block));
    open_ = length;
}

/// Moves the last block, which has no room for the short `more`, into a buffer of the run's own pool, with as much of
/// `more` as fits, and opens a full block for the rest, an octet at least: the next octets then go on there, where
/// after none they would begin a small one. It does nothing, and says so, where no run is under way, or a
/// constant is evaluated, whose blocks come from no pool (TYPE-24, condition 3).
bool bytes::fill_buffer(const bytes& more) {
    if (making != detail::constant_stage::none || run_pools::current() == nullptr) {
        return false;
    }
    absl::Cord& value = access::cord(*this);
    const absl::Cord& octets = access::cord(more);
    open_buffer buffer = run_pools::own().take();
    const std::size_t taken = std::min(octets.size() - 1, buffer.capacity() - open_);
    char* const end = copied_to(buffer.data(), value.Subcord(value.size() - open_, open_));
    (void)copied_to(end, octets.Subcord(0, taken));
    bytes full = std::move(buffer).close(open_ + taken);
    // Made before the value changes: where the system has no memory for it, the value and `open_` stay as they were.
    absl::CordBuffer block = absl::CordBuffer::CreateWithCustomLimit(full_block, full_block);
    put(block, octets.Subcord(taken, octets.size() - taken));
    value.RemoveSuffix(open_);
    open_ = 0;
    value.Append(std::move(access::cord(full)));
    const std::size_t length = block.length();
    value.Append(std::move(block));
    open_ = length;
    return true;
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
        bytes copied{more};
        value.Append(std::move(access::cord(copied)));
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

bytes open_buffer::close(std::size_t size) && {
    if (data_ == nullptr || size > capacity()) {
        throw std::invalid_argument("hglrt: a buffer is closed with more octets than it has, or a second time");
    }
    open_buffer closed{std::move(*this)};
    const std::string_view whole{closed.data_, closed.capacity()};
    if (size <= whole.size() / short_share) {
        return bytes{whole.substr(0, size)};
    }
    // The block is the whole buffer, so that Abseil's estimate of what a part of it keeps counts all of it.
    absl::Cord block = absl::MakeCordFromExternal(whole, [closed = std::move(closed)] {});
    block.RemoveSuffix(whole.size() - size);
    bytes value;
    bytes::access::cord(value) = std::move(block);
    return value;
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
