// Core's list and set folds (RED-2 through RED-5).
#pragma once

#include <hglrt/calls.h>

#include <hglrt/continuation.h>
#include <hglrt/endpoints.h>
#include <hglrt/keyed.h>
#include <hglrt/list_endpoints.h>
#include <hglrt/made.h>

#include <hgraph/types/generated.h>

#include <array>
#include <optional>
#include <tuple>
#include <type_traits>
#include <utility>
#include <vector>

namespace hglrt {

/// The connections and values an ordered fold's callback captures (FN-14),
/// handed to each step as one wiring-time `hgraph::Scalar<"captures", ...>`.
/// It is a `std::tuple` in all but name: hgraph maps a `std::tuple` to its
/// native tuple value (hgraph#2000), which a connection has none of, and
/// leaves a type of its own as the C++ value it is given.
template <class... T>
struct captures : std::tuple<T...> {
    using std::tuple<T...>::tuple;
};

namespace ordered_reduce_detail {

/// FN-14: a capture as the child graph of `wiring` reads it: a value is
/// itself, and a connection of the graph around it is an input of the child.
template <class T>
T entered(hgraph::Wiring&, const T& value) {
    return value;
}

/// hgraph finds the producer of a port of another graph by itself, but takes
/// a port that is itself an input of that graph for the child's own input of
/// the same index. The capture is registered here, as the port it is: a
/// `REF<S>` keeps its designation, beside a value port of the same source
/// (TIME-10, FN-16; core's END-10).
template <class S>
hgraph::Port<S> entered(hgraph::Wiring& wiring, const hgraph::Port<S>& port) {
    auto inner = wiring.capture_outer_source(port.erased());
    Calls::inherit(port.erased(), inner);
    if constexpr (detail::holds_abstract<S>) {
        return detail::given_inside<S>(wiring, inner, [port] { return port.own(); }, port.facts());
    }
    return {wiring, std::move(inner)};
}

/// EXPR-9, EXPR-15: a fixed list or struct made of separate connections has
/// no output of its own for a `REF<S>` input to be bound to. It is registered
/// as the `S` it is, with a source for each part, and the graph that gives it
/// to a reference input makes the reference there, where its first designation
/// is published as the step starts.
template <class S>
hgraph::Port<hgraph::REF<S>> entered(hgraph::Wiring& wiring, const hgraph::Port<hgraph::REF<S>>& port) {
    auto source = port.erased();
    if (source.is_structural_source()) {
        source.schema = hgraph::schema_descriptor<S>::ts_meta();
    }
    auto inner = wiring.capture_outer_source(std::move(source));
    Calls::inherit(port.erased(), inner);
    return {wiring, std::move(inner)};
}

template <class... T>
captures<T...> entered(hgraph::Wiring& wiring, const captures<T...>& outer) {
    return std::apply(
        // Braces register the captures in their written order.
        [&](const auto&... capture) { return captures<T...>{entered(wiring, capture)...}; },
        static_cast<const std::tuple<T...>&>(outer)
    );
}

/// The callback as the graph of the present branch, with its captures as
/// inputs of that graph.
template <class Combiner, class Accumulator, class Member, class... Captures>
struct EnteredCombiner {
    static hgraph::Port<Accumulator> compose(
        hgraph::Wiring& wiring, hgraph::Port<Accumulator> accumulator, hgraph::Port<Member> member,
        hgraph::Scalar<"captures", Captures>... captures
    ) {
        return Combiner::compose(wiring, accumulator, member,
                                 hgraph::Scalar<"captures", Captures>{entered(wiring, captures.value())}...);
    }
};

template <class Accumulator, class Member>
struct MemberPresent {
    static void eval(
        hgraph::In<"accumulator", Accumulator, hgraph::InputValidity::Unchecked> accumulator,
        hgraph::In<"member", Member, hgraph::InputValidity::Unchecked> member,
        hgraph::Out<hgraph::TS<hgraph::Bool>> out
    ) {
        const auto present = detail::crossing_valid<Accumulator>(accumulator) &&
                             detail::crossing_valid<Member>(member);
        if (!out.valid() || present != out.value().checked_as<hgraph::Bool>()) {
            out.set(present);
        }
    }
};

template <class Accumulator, class Member>
struct PassAccumulator {
    static hgraph::Port<Accumulator> compose(
        hgraph::Wiring&, hgraph::Port<Accumulator> accumulator, hgraph::Port<Member>
    ) {
        return accumulator;
    }
};

template <class Combiner, class Accumulator, class Member, class... Captures>
struct GuardedCombiner {
    static hgraph::Port<Accumulator> compose(
        hgraph::Wiring& wiring, hgraph::Port<Accumulator> accumulator, hgraph::Port<Member> member,
        hgraph::Scalar<"captures", Captures>... captures
    ) {
        // RED-2, RED-5: either the accumulator or the active member can arrive
        // or be withdrawn. Select the combiner only while both satisfy HGL
        // `valid`; otherwise forward the accumulator (including its invalid
        // state) so the step stops and resets its state.
        Calls step;
        const auto present = hgraph::wire<MemberPresent<Accumulator, Member>>(wiring, accumulator, member);
        const std::array inputs{accumulator.erased(), member.erased()};
        // Reserve the two explicit slots before any additional captures.
        auto origins = Calls::inputs(inputs);
        std::vector<hgraph::SwitchBranchGraph> branches;
        // FN-14: the step registers any connections the callback captures,
        // and the present branch the step's. The switch carries them.
        using Present = EnteredCombiner<Combiner, Accumulator, Member, Captures...>;
        auto branch = compile_child<Present>(wiring, std::move(origins), entered(wiring, captures.value())...);
        branches.push_back({hgraph::Value{hgraph::Bool{true}}, std::move(branch)});
        hgraph::SwitchBranchGraph absent{
            {}, hgraph::compile_subgraph<PassAccumulator<Accumulator, Member>>(wiring)};
        return {wiring, hgraph::compiled::switch_(wiring, present.erased(), inputs, std::move(branches),
                                                 std::move(absent))};
    }
};

/// RED-2: a gap is a publication, including a position skipped over on
/// growth. Keep quiet gaps quiet on later updates to other positions.
template <class Member, class Nullable, bool Tree>
struct NullablePositions {
    static void eval(
        hgraph::In<"items", hgraph::TSL<Member>, hgraph::InputValidity::Unchecked> items,
        hgraph::Out<hgraph::TSL<Nullable>> out
    ) {
        if (items.size() == 0 && !items.valid()) {
            if (out.valid()) {
                fn_invalidate(out);
            }
            return;
        }
        // RED-3: the tree takes its first position separately as the seed.
        constexpr std::size_t offset = Tree ? 1 : 0;
        const auto size = items.size() > offset ? items.size() - offset : 0;
        const auto held = out.size();
        if (held != size || !out.valid()) {
            detail::resized(out, size);
        }
        const auto write = [&](std::size_t index) {
            const auto member = items[index];
            const auto value = fn_valid(member) ? whole<Member>::read(member) : std::nullopt;
            publisher<Nullable>::whole(out[index - offset], value, std::source_location::current());
        };
        // TIME-10, CTRL-13: a new designation samples only its valid
        // members. Its gaps must also replace the old list's values.
        const bool sampled = items.base().delta_is_sampled_rebind();
        for (std::size_t index = sampled ? 0 : held; index < size; ++index) {
            write(index + offset);
        }
        if (sampled) {
            return;
        }
        const auto update = [&](std::size_t index) {
            if (index < items.size() && index >= offset && index - offset < held) {
                write(index);
            }
        };
        for (const auto& [index, member] : items.modified_items()) {
            static_cast<void>(member);
            update(index);
        }
        for (const std::size_t index : items.removed_positions()) {
            update(index);
        }
    }
};

/// RED-2, RED-4, RED-6: both readers traverse the same set snapshot in
/// SDK order. Its first member starts the tree, even without an identity.
template <class K, class Member, class Zero>
struct SetHead {
    static void eval(
        hgraph::In<"items", hgraph::TSS<K>, hgraph::InputValidity::Unchecked> items,
        hgraph::In<"zero", Zero, hgraph::InputValidity::Unchecked> zero,
        hgraph::Out<Member> out
    ) {
        const hgraph::TSSInputView& given = items;
        const auto where = std::source_location::current();
        if (given.valid()) {
            for (const auto& raw : given.values()) {
                if (!out.valid() || given.modified() || given.base().delta_is_sampled_rebind()) {
                    publisher<Member>::whole(out, keyed_detail::key_of<K>(raw), where);
                }
                return;
            }
            // RED-6: the omitted identity is a never-publishing Member.
            // A nullable port adds a second optional for a published null.
            const auto held = whole<Zero>::read(zero);
            std::optional<K> identity;
            if constexpr (std::is_same_v<Zero, Member>) {
                identity = held;
            } else {
                identity = held.value_or(std::nullopt);
            }
            if (identity) {
                publisher<Member>::whole(out, *identity, where);
                return;
            }
        }
        if (out.valid()) {
            fn_invalidate(out);
        }
    }
};

/// RED-4: regroup the remaining members on each membership change.
/// Only value callbacks use this route, so no state follows a position.
template <class K, class Member>
struct SetTail {
    static void eval(
        hgraph::In<"items", hgraph::TSS<K>, hgraph::InputValidity::Unchecked> items,
        hgraph::Out<hgraph::TSL<Member>> out
    ) {
        const hgraph::TSSInputView& given = items;
        std::vector<K> members;
        if (given.valid()) {
            for (const auto& raw : given.values()) {
                members.push_back(keyed_detail::key_of<K>(raw));
            }
        }
        const auto size = members.empty() ? 0 : members.size() - 1;
        if (!out.valid() || out.size() != size) {
            detail::resized(out, size);
        }
        for (std::size_t i = 0; i < size; ++i) {
            publisher<Member>::whole(out[i], members[i + 1], std::source_location::current());
        }
    }
};

/// RED-3, RED-6: left-group the tree. A singleton has no callback and
/// changes of the identity cannot wake a nonempty tree.
template <class Member, class Nullable>
struct TreeHead {
    static void eval(
        hgraph::In<"items", hgraph::TSL<Member>, hgraph::InputValidity::Unchecked> items,
        hgraph::In<"zero", Nullable, hgraph::InputValidity::Unchecked> zero,
        hgraph::Out<Nullable> out
    ) {
        if (items.size() == 0) {
            // RED-8: null means no tree identity, even in a graph.
            const auto identity = items.valid() && zero.valid() ? endpoint_read<Nullable>::value(zero)
                                                                : std::nullopt;
            if (identity.has_value()) {
                publisher<Nullable>::whole(out, identity, std::source_location::current());
            } else if (out.valid()) {
                fn_invalidate(out);
            }
            return;
        }
        const auto first = items[0];
        // TIME-10: sample position zero even on a gap-to-gap rebind.
        if (!out.valid() || items.base().delta_is_sampled_rebind() || first.modified() ||
            detail::lost(items, first, 0) ||
            (!fn_valid(first) && endpoint_read<Nullable>::value(out).has_value())) {
            const auto value = fn_valid(first) ? whole<Member>::read(first) : std::nullopt;
            publisher<Nullable>::whole(out, value, std::source_location::current());
        }
    }
};

} // namespace ordered_reduce_detail

/// RED-5: fold the valid positions of a growing list from a live seed.
template <class Combiner, class Accumulator, class Member, class... Captures>
hgraph::Port<Accumulator> ordered_list_reduce(
    hgraph::Wiring& wiring, hgraph::Port<hgraph::TSL<Member>> items, hgraph::Port<Accumulator> zero,
    const Captures&... captures
) {
    using Step = ordered_reduce_detail::GuardedCombiner<Combiner, Accumulator, Member, Captures...>;
    auto result = hgraph::compiled::reduce_(
        wiring, items.erased(), hgraph::compile_subgraph<Step>(wiring, captures...),
        zero.erased(), hgraph::compiled::ReduceOrder::Ordered
    );
    return {wiring, std::move(result)};
}

namespace ordered_reduce_detail {
/// RED-2, TIME-9a.1: the SDK compiles one callback for every position.
/// Its ports carry the common concrete fields, including the seed's.
template <class S>
struct StepSlot {
    using type = S;
};
template <detail::crosses_given S>
struct StepSlot<S> {
    using type = detail::CrossingSlot<S>;
};
template <class S>
using Slot = typename StepSlot<S>::type;

template <class Combiner, class A, class M, bool CarryMember, class... Captures>
struct GivenStep {
    using Member = std::conditional_t<CarryMember, Slot<M>, M>;
    inline static thread_local GivenStep* current = nullptr;
    GivenStep* outer = std::exchange(current, this);
    detail::Crossing<A> accumulator;
    detail::Crossing<M> member;
    /// Whether the graph wired last gives another struct than its accumulator was
    /// taken to have.
    bool moved = false;
    ~GivenStep() { current = outer; }

    template <class S>
    static auto read(hgraph::Wiring& wiring, const detail::Crossing<S>& crossing, const hgraph::Port<Slot<S>>& input) {
        if constexpr (detail::crosses_given<S>) {
            return crossing.receive(wiring, input);
        } else {
            return input;
        }
    }

    static hgraph::Port<Slot<A>> compose(hgraph::Wiring& wiring, hgraph::Port<Slot<A>> total,
                                         hgraph::Port<Member> part, hgraph::Scalar<"captures", Captures>... captures) {
        auto& step = *current;
        auto value = [&] {
            if constexpr (CarryMember) {
                return read(wiring, step.member, part);
            } else {
                return part;
            }
        }();
        auto result = Combiner::compose(wiring, read(wiring, step.accumulator, total), value, captures...);
        if constexpr (detail::crosses_given<A>) {
            if (step.accumulator.take(result.given())) {
                step.moved = true;
                return never<Slot<A>>(wiring);
            }
            return step.accumulator.give(wiring, result);
        } else {
            return result;
        }
    }

    /// RED-5, TIME-9a.1: an accumulator is the seed or what a step gives, and has the
    /// struct that both have. A null seed has none. So the step is wired again where
    /// it gives another struct than it was taken to, which can happen three times at
    /// most: from none to a struct, to its name alone, and to the declared type.
    template <class Item>
    hgraph::Port<Slot<A>> fold(hgraph::Wiring& wiring, const hgraph::Port<hgraph::TSL<Item>>& items,
                               const hgraph::Port<A>& zero, const Captures&... captures) {
        if constexpr (!detail::crosses_given<A>) {
            return ordered_list_reduce<GivenStep>(wiring, items, zero, captures...);
        } else {
            using Guarded = GuardedCombiner<GivenStep, Slot<A>, Item, Captures...>;
            accumulator.take(zero.given());
            std::optional<hgraph::CompiledSubGraph> step;
            {
                Recomposition composition;
                do {
                    if (step) {
                        composition.again();
                    }
                    moved = false;
                    step.emplace(hgraph::compile_subgraph<Guarded>(wiring, captures...));
                } while (moved);
            }
            const auto seed = accumulator.give(wiring, zero);
            return {wiring, hgraph::compiled::reduce_(wiring, items.erased(), *std::move(step), seed.erased(),
                                                      hgraph::compiled::ReduceOrder::Ordered)};
        }
    }

    /// The members as they cross, where the graph knows a struct that all have.
    std::optional<hgraph::Port<hgraph::TSL<Slot<M>>>> positions(hgraph::Wiring& wiring,
                                                               const hgraph::Port<hgraph::TSL<M>>& items) {
        if constexpr (detail::crosses_given<M>) {
            if (!items.parts() || items.facts()->open_parts) {
                return std::nullopt;
            }
            for (const auto& part : *items.parts()) {
                member.take(part.second);
            }
            if (!member.carries()) {
                return std::nullopt;
            }
            return detail::live_positions<Slot<M>>(wiring, items,
                                                   [&](const auto& value) { return member.give(wiring, value); });
        } else {
            return items;
        }
    }
};
} // namespace ordered_reduce_detail

/// RED-5: run the ordinary guarded fold, crossing each step through the
/// same schema. Where no common struct exists the declared fields remain.
template <class Combiner, class A, class M, class... Captures>
hgraph::Port<A> given_list_reduce(hgraph::Wiring& wiring, hgraph::Port<hgraph::TSL<M>> items, hgraph::Port<A> zero,
                                   const Captures&... captures) {
    using Step = ordered_reduce_detail::GivenStep<Combiner, A, M, true, Captures...>;
    Step step;
    const auto positions = step.positions(wiring, items);
    if (!positions) {
        // RED-5: even an empty or heterogeneous list retains the seed.
        using Declared = ordered_reduce_detail::GivenStep<Combiner, A, M, false, Captures...>;
        Declared fallback;
        const auto result = fallback.fold(wiring, items, zero, captures...);
        return Declared::read(wiring, fallback.accumulator, result);
    }
    const auto result = step.fold(wiring, *positions, zero, captures...);
    return Step::read(wiring, step.accumulator, result);
}

/// RED-4: the selected associative, commutative callback may group from the left.
template <class Combiner, class Member, class K, class Zero, class... Captures>
hgraph::Port<Member> set_reduce(
    hgraph::Wiring& wiring, hgraph::Port<hgraph::TSS<K>> items, hgraph::Port<Zero> zero,
    const Captures&... captures
) {
    using Head = ordered_reduce_detail::SetHead<K, Member, Zero>;
    using Tail = ordered_reduce_detail::SetTail<K, Member>;
    const auto first = hgraph::wire<Head>(wiring, items, zero);
    const auto rest = hgraph::wire<Tail>(wiring, items);
    return ordered_list_reduce<Combiner>(wiring, rest, first, captures...);
}

/// RED-2: normalize positions before the validity guard. A published
/// null keeps the callback running, while loss of its accumulator stops it.
template <class Combiner, class Nullable, bool Tree, class Accumulator, class Member, class... Captures>
hgraph::Port<Accumulator> nullable_list_reduce(
    hgraph::Wiring& wiring, hgraph::Port<hgraph::TSL<Member>> items, hgraph::Port<Accumulator> zero,
    const Captures&... captures
) {
    using Positions = ordered_reduce_detail::NullablePositions<Member, Nullable, Tree>;
    const auto positions = hgraph::wire<Positions>(wiring, items);
    if constexpr (Tree) {
        using Head = ordered_reduce_detail::TreeHead<Member, Nullable>;
        const auto first = hgraph::wire<Head>(wiring, items, zero);
        return ordered_list_reduce<Combiner>(wiring, positions, first, captures...);
    } else {
        return ordered_list_reduce<Combiner>(wiring, positions, zero, captures...);
    }
}

} // namespace hglrt
