// The description of a type, which a generic native function is given for each of its generic type parameters
// (NATIVE-7, docs/design/described-types.md). One provider then serves every struct of every program.
//
// A description is constant data that the generated code holds, `constinit` in the unit that has the call. It has one
// address for the run, so a provider may keep what it worked out for one. Two addresses do not say that two types
// differ: two units may each have a description of one type.
//
// A provider's header includes this file (format 7), so it stays where it is, and it includes nothing of hgraph's.
#pragma once

#include <cstddef>
#include <cstdint>
#include <span>
#include <string_view>

namespace hglrt {

/// What a described type is. A later release can add a kind, so a `switch` over one ends with a failure for the rest.
enum class kind {
    i64,
    f64,
    boolean,
    str,
    bytes,
    date,
    time,
    datetime,
    duration,
    enumeration,
    structure,
    /// A list of any length.
    list,
    /// A list of `size` elements.
    fixed_list,
    tuple,
    /// A dictionary whose key is a scalar or an enum.
    dictionary,
    nullable,
};

/// A type as HGL has it. An `atomic<V>` in a composite is described as `V`, which is what an ordinary value holds
/// (TYPE-9).
struct description {
    /// A field of a struct.
    struct field {
        std::string_view name;
        const description& type;
        /// Whether a construction that leaves the field out takes a default (TYPE-5).
        bool has_default;
    };

    /// A member of an enum.
    struct member {
        std::string_view name;
        std::int64_t number;
    };

    hglrt::kind kind;
    /// The type as HGL writes it: `Fill`, `list<Leg, 2>`, `f64?`.
    std::string_view text;
    /// A struct's, in the order of a constructed value: inherited ones first (TYPE-4).
    std::span<const field> fields{};
    /// A tuple's positions, none of them null.
    std::span<const description* const> parts{};
    /// A nullable's payload, a list's element, a dictionary's value. Null for any other kind.
    const description* inner = nullptr;
    /// A dictionary's key. Null for any other kind.
    const description* key = nullptr;
    /// A fixed list's length.
    std::size_t size = 0;
    /// An enum's, in declared order (TYPE-7).
    std::span<const member> members{};
};

} // namespace hglrt
