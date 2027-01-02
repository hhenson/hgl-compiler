// What a graph's `if` and `switch` over a connection need beside hgraph's
// `compiled::switch_` (CTRL-2, CTRL-3, CTRL-6, CTRL-13 to CTRL-15): the
// branch that never ticks, which an `if` with no `else` selects, and the
// branch that fails, which a `switch` with no `default` selects where no
// case has the selector's value.
//
// The compiler writes each branch of an `if` or a `switch` over a connection
// as a child graph, compiled with hgraph's `compile_subgraph`, and wires
// them with hgraph's `compiled::switch_` (`<hgraph/types/generated.h>`): it
// starts the branch a key selects, stops the one before, and keeps the
// branch while the key is published again as it was. The helpers below give
// branches their never-ticking and unmatched forms, and a child's result a
// terminal of its own where hgraph requires one.
#pragma once

#include <hglrt/admitted.h>
#include <hglrt/calls.h>
#include <hglrt/composing.h>
#include <hglrt/failure.h>
#include <hglrt/key_forwards.h>
#include <hglrt/key_ticks.h>
#include <hglrt/keyed.h>
#include <hglrt/list_endpoints.h>
#include <hglrt/struct_tests.h>
#include <hglrt/structs.h>
#include <hglrt/value_text.h>

#include <hgraph/types/generated.h>
#include <hgraph/types/time_series/ts_delta.h>

#include <exception>
#include <functional>
#include <memory>
#include <optional>
#include <span>
#include <string>
#include <string_view>
#include <type_traits>
#include <utility>
#include <vector>

namespace hglrt {

/// CTRL-4: retain a selected binding's reference when a child bundles it
/// with its siblings. hgraph adapts structural sources and paths through
/// reference outputs before the structural terminal takes their designations.
template <class S>
hgraph::Port<hgraph::REF<S>> selection_reference(const hgraph::Port<S>& source) {
    auto& wiring = source.checked_wiring();
    return hgraph::Port<hgraph::REF<S>>{wiring, hgraph::graph_wiring_detail::adapt_source_for_input(
        wiring, hgraph::schema_descriptor<hgraph::REF<S>>::ts_meta(), source.erased())};
}

/// CTRL-4, CTRL-14: a selected field is an independently retargetable
/// output. Project its reference before presenting it as an HGL connection
/// so another child can return it as a complete terminal.
template <std::size_t I, class S>
auto selection_field(const hgraph::Port<S>& bundle) {
    const auto field = field_port<I>(bundle);
    if constexpr (detail::holds_abstract<S>) {
        // CTRL-14: GivenBranches already sampled the concrete output.
        return field;
    } else {
        return selection_reference(field).template as<typename decltype(field)::schema>();
    }
}

// ---- A branch that never ticks (CTRL-3, CTRL-13) --------------------------

/// The node of a connection of the schema `S` that never ticks: it has no
/// input and asks for no evaluation, so it is never evaluated and its
/// output is never valid.
template <class S>
struct Never {
    /// TIME-9a.1: "A missing `else` does not count" (`stands_for_none`).
    static constexpr auto name = detail::never_name;

    /// SET-1: the branch before it may have left keys that have no value.
    static void start([[maybe_unused]] hgraph::Out<S> out) {
        if constexpr (key_ticks::KeyTicks<S>::any) {
            keyed_detail::drop_left_parts(keyed_detail::output_view(out));
        }
    }

    static void eval([[maybe_unused]] hgraph::Out<S> out) {}
};

/// CTRL-3: "A consumed temporal if without else supplies a typed
/// never-ticking branch, not a default scalar." CTRL-13: "With no `else`,
/// under a temporal condition it is a connection of `T` that never ticks
/// while the condition is false". What the branch of no `else` gives: a
/// connection of `S` on `wiring` that never ticks.
template <class S>
hgraph::Port<S> never(hgraph::Wiring& wiring) {
    return hgraph::wire<Never<S>>(wiring);
}

namespace detail {
/// FN-11: whether a lifted call has the whole value of `fields`, a struct: "A
/// struct ... is supplied only where it is `all_valid` as well".
template <class E>
bool admits_whole(const E& fields) {
    return fn_admitted(fields) && readable(fields);
}
} // namespace detail

/// The node of `whole_port`: the whole value of the struct `S`, as the abstract
/// struct `A`, at each tick on which a lifted call has it (FN-11).
template <class S, class A>
struct WholeStruct {
    static constexpr auto name = "hgl.whole_struct";

    static void eval(hgraph::In<"fields", S, hgraph::InputValidity::Unchecked> fields, hgraph::Out<hgraph::TS<A>> out) {
        if (detail::admits_whole(fields)) {
            hglrt::publish(out, A(detail::value_of(fields)));
        } else if (fn_valid(out)) {
            fn_invalidate(out);
        }
    }
};

/// The node of `held_back_port`: whether the struct `S` is valid and has no whole
/// value for a lifted call (FN-11). It ticks as that changes. A plain abstract
/// `S` has no whole value.
template <class S>
struct HeldBack {
    static constexpr auto name = "hgl.held_back";

    static void eval(hgraph::In<"fields", S, hgraph::InputValidity::Unchecked> fields,
                     hgraph::Out<hgraph::TS<hgraph::Bool>> out) {
        const bool held = fn_valid(fields) && !detail::admits_whole(fields);
        if (held != (out.valid() && out.value().template checked_as<hgraph::Bool>())) {
            out.set(held);
        }
    }
};

/// TIME-9a.3: inspect a whole collection without constructing abstract
/// values. The lifted call reports gaps after admission (FN-11, FN-12).
template <class S>
struct StructureGuard {
    static constexpr auto name = "hgl.structure_guard";

    static void eval(hgraph::In<"fields", S, hgraph::InputValidity::Unchecked> fields,
                     hgraph::Out<detail::StructureState> out) {
        auto state = detail::supplied;
        if (detail::holds_back(fields)) {
            state = detail::incomplete;
        } else if (detail::holds_back<true>(fields)) {
            state = detail::unreadable;
        }
        detail::publish_guard(out, state, fn_modified(fields));
    }
};

namespace detail {
/// ERR-7, ERR-8.3, RED-2: a reused child cannot capture a port of
/// its first host. Send a snapshot on each publication, with the changed
/// fields marked so that subsequent deliveries preserve sibling silence.
/// A fresh host samples every valid field. No endpoint escapes its graph.
struct FieldSample;
/// A sender gets a fresh identity on every activation (RED-5, ERR-8).
struct FieldOrigin {};
using SampleSource = std::shared_ptr<const FieldOrigin>;
using SampleState = hgraph::State<configured<SampleSource>>;
using SamplePtr = std::shared_ptr<const FieldSample>;
using Delivery = hgraph::TS<configured<SamplePtr>>;

/// TIME-7: crossing.cpp also handles partial collections and key changes.
SamplePtr sample_fields(const hgraph::TSInputView& input, const SampleSource& source, bool valid, bool modified);
bool sample_valid(const FieldSample& sample);
bool sample_modified(const FieldSample& sample);

/// RED-5, SET-1: a packet may carry keys while its value is absent. A null
/// beside one is a value (TYPE-15).
template <class S, class E>
bool crossing_valid(const E& input) {
    if constexpr (std::same_as<S, Delivery>) {
        return input.valid() && sample_valid(*endpoint_read<Delivery>::delta(input));
    } else if constexpr (std::same_as<S, null_or<Delivery>>) {
        return endpoint_read<S>::is_null(input) || crossing_valid<Delivery>(held_view(input));
    } else {
        return fn_valid(input);
    }
}

/// ERR-8.3: only a publication of the original argument restarts a part.
template <class S, class E>
bool crossing_modified(const E& input) {
    if constexpr (std::same_as<S, Delivery>) {
        return fn_modified(input) && sample_modified(*endpoint_read<Delivery>::delta(input));
    } else if constexpr (std::same_as<S, null_or<Delivery>>) {
        return endpoint_read<S>::is_null(input) ? fn_modified(child<0>(input))
                                                : crossing_modified<Delivery>(held_view(input));
    } else {
        return fn_modified(input);
    }
}

void deliver_fields(const hgraph::TSOutputView& output, const FieldSample& sample, SampleSource& previous);

/// Some SDK views are themselves the untyped input, others wrap it.
inline decltype(auto) sample_input(const auto& input) {
    if constexpr (requires { input.base(); }) {
        return input.base();
    } else {
        return input;
    }
}

template <class S>
struct SendFields {
    static constexpr auto name = "hgl.send_fields";
    static constexpr bool schedule_on_start = true;

    static void start(SampleState state) { state.set(configured<SampleSource>{std::make_shared<FieldOrigin>()}); }

    static void eval(hgraph::In<"fields", S, hgraph::InputValidity::Unchecked> fields,
                     SampleState state, hgraph::Out<Delivery> out) {
        const bool valid = fn_valid(fields);
        if (valid || key_ticks::KeyTicks<S>::any) {
            out.set(configured<SamplePtr>{sample_fields(sample_input(fields), state.get().held, valid,
                                                        fn_modified(fields))});
        } else if (out.valid()) {
            fn_invalidate(out);
        }
    }
};

/// SET-1: a key may enter or leave without a value tick.
template <class S>
struct SendKeyedFields : SendFields<S> {
    static constexpr auto name = "hgl.send_keyed_fields";

    static void eval(hgraph::In<"fields", S, hgraph::InputValidity::Unchecked> fields,
                     hgraph::In<"keys", hgraph::SIGNAL, hgraph::InputValidity::Unchecked>,
                     SampleState state, hgraph::Out<Delivery> out) {
        SendFields<S>::eval(std::move(fields), std::move(state), std::move(out));
    }
};

template <class S>
struct ReceiveFields {
    static constexpr auto name = "hgl.receive_fields";
    static constexpr bool schedule_on_start = true;

    static void start(SampleState state) { state.set(configured<SampleSource>{}); }

    static void eval(hgraph::In<"sample", Delivery, hgraph::InputValidity::Unchecked> sample,
                     SampleState state, hgraph::Out<S> out) {
        auto& previous = state.modify().held;
        if (sample.valid()) {
            const auto held = endpoint_read<Delivery>::delta(sample);
            if (sample_input(sample).delta_is_sampled_rebind()) {
                previous.reset();
            }
            deliver_fields(keyed_detail::output_view(out), *held, previous);
            if constexpr (key_ticks::KeyTicks<S>::any) {
                keyed_detail::pass_keys_on(keyed_detail::output_view(out));
            }
        } else {
            previous.reset();
            if (fn_valid(out)) {
                fn_invalidate(out);
            }
        }
    }
};

template <class S>
hgraph::WiringPortRef send_fields(hgraph::Wiring& wiring, const hgraph::WiringPortRef& port) {
    const hgraph::Port<S> fields{wiring, port};
    if constexpr (key_ticks::KeyTicks<S>::any) {
        return hgraph::wire<SendKeyedFields<S>>(wiring, fields, key_ticks::KeyTicks<S>::of(wiring, fields)).erased();
    } else {
        return hgraph::wire<SendFields<S>>(wiring, fields).erased();
    }
}

template <class S>
hgraph::WiringPortRef receive_fields(hgraph::Wiring& wiring, const hgraph::WiringPortRef& port) {
    return hgraph::wire<ReceiveFields<S>>(wiring, hgraph::Port<Delivery>{wiring, port}).erased();
}

/// TYPE-9: a null mark and the samples beside it, as one output for a host to
/// follow. CTRL-2: a selection can go from a null to a connection whose mark never
/// ticks. Its delta does not say that the null is gone, so the mark is asked itself.
struct GiveNullable {
    static constexpr auto name = "hgl.give_nullable";

    static void eval(hgraph::In<"null", hgraph::TS<hgraph::Bool>, hgraph::InputValidity::Unchecked> null,
                     hgraph::In<"sample", Delivery, hgraph::InputValidity::Unchecked> sample,
                     hgraph::Out<null_or<Delivery>> out) {
        const auto mark = child<0>(out);
        const auto held = held_view(out);
        if (null.valid()) {
            if (held.valid()) {
                fn_invalidate(held);
            }
            if (!mark.valid() || fn_modified(null)) {
                mark.set(true);
            }
            return;
        }
        if (mark.valid()) {
            fn_invalidate(mark);
        }
        if (!sample.valid()) {
            if (held.valid()) {
                fn_invalidate(held);
            }
        } else if (!held.valid() || fn_modified(sample)) {
            held.set(configured<SamplePtr>{endpoint_read<Delivery>::delta(sample)});
        }
    }
};

/// Whether `S` is the form of a `Shape?`, `Shape` a plain abstract struct.
template <class S>
inline constexpr bool abstract_nullable = false;
template <plain_abstract S>
inline constexpr bool abstract_nullable<null_or<S>> = true;

/// Whether a connection of `S` takes its struct through a capture or a fold.
template <class S>
concept crosses_given = plain_abstract<S> || abstract_nullable<S>;

/// The form in which one crosses. TYPE-9: a `Shape?` has its null mark beside the
/// samples of the struct that it holds.
template <crosses_given S>
using CrossingSlot = std::conditional_t<abstract_nullable<S>, null_or<Delivery>, Delivery>;

/// TIME-9a.1: the schema travels at composition time. Only the samples
/// cross as temporal inputs. A declared abstract source stays abstract.
template <class S>
struct Crossing {
    /// The struct whose fields cross, and what is known beside it.
    const SchemaMeta* own = declared();
    GivenFactsRef facts;

    /// Takes one more connection that crosses here. They have the struct that all
    /// have, as those of a selection. Returns whether that changed what is known.
    bool take(const GivenSource& given) {
        taken_.take(given);
        const auto* before = std::exchange(own, taken_.own());
        // TIME-9a: these facts name no producer or lookup of the other host.
        const auto known = std::exchange(facts, taken_.facts());
        const auto says = [](const GivenFactsRef& held) {
            return held ? std::pair{held->known, held->none} : std::pair<const SchemaMeta*, bool>{};
        };
        return before != own || says(known) != says(facts);
    }
    /// Whether fields beyond the declared ones cross.
    [[nodiscard]] bool carries() const { return own != declared(); }

    /// `port`, one of those taken, as it crosses.
    hgraph::Port<Delivery> give(hgraph::Wiring& wiring, const hgraph::Port<S>& port) const {
        const auto given = port.given();
        check_crossing(given);
        const auto source = given.source.schema == own
                                ? given.source
                                : SelectionShape{declared(), own, own, facts, {}}.pack(wiring, given);
        const auto encode = carries() ? struct_wiring(own).send : send_fields<S>;
        return {wiring, encode(wiring, source)};
    }

    hgraph::Port<Delivery> send(hgraph::Wiring& wiring, const hgraph::Port<S>& port) {
        take(port.given());
        return give(wiring, port);
    }

    hgraph::Port<S> receive(hgraph::Wiring& wiring, const hgraph::Port<Delivery>& port) const {
        const auto decode = carries() ? struct_wiring(own).receive : receive_fields<S>;
        return {wiring, GivenSource{decode(wiring, port.erased()), facts}};
    }

  private:
    static const SchemaMeta* declared() { return hgraph::schema_descriptor<S>::ts_meta(); }

    CarriedStruct taken_{declared()};
};

/// TYPE-9, TIME-9a.1: the same of a `Shape?`, whose struct is that of what it holds.
/// A null has none.
template <plain_abstract S>
struct Crossing<null_or<S>> {
    using Slot = null_or<Delivery>;
    Crossing<S> held;

    bool take(const GivenSource& given) {
        return held.take(given_child(given, 1, hgraph::schema_descriptor<null_or<S>>::ts_meta()));
    }
    [[nodiscard]] bool carries() const { return held.carries(); }

    hgraph::Port<Slot> give(hgraph::Wiring& wiring, const hgraph::Port<null_or<S>>& port) const {
        return hgraph::wire<GiveNullable>(wiring, field_port<0>(port), held.give(wiring, field_port<1>(port)));
    }

    hgraph::Port<Slot> send(hgraph::Wiring& wiring, const hgraph::Port<null_or<S>>& port) {
        take(port.given());
        return give(wiring, port);
    }

    hgraph::Port<null_or<S>> receive(hgraph::Wiring& wiring, const hgraph::Port<Slot>& port) const {
        std::vector<GivenSource> parts{GivenSource{field_port<0>(port).erased()},
                                       held.receive(wiring, field_port<1>(port)).given()};
        return {wiring, structural_given(hgraph::schema_descriptor<null_or<S>>::ts_meta(), std::move(parts))};
    }
};

template <class S>
void register_given() {
    static const bool once = [] {
        register_struct_wiring(
            hgraph::schema_descriptor<S>::ts_meta(),
            {send_fields<S>, receive_fields<S>, [](hgraph::Wiring& wiring) { return never<S>(wiring).erased(); },
             [](hgraph::Wiring& wiring, const hgraph::WiringPortRef& own, const std::type_info& as) {
                 hgraph::WiringPortRef whole;
                 using T = struct_of_schema_t<S>;
                 [&]<class... A>(std::type_identity<std::tuple<A...>>) {
                     static_cast<void>(((typeid(A) == as &&
                                         (register_leaf<T>(),
                                          whole = hgraph::wire<WholeStruct<S, A>>(wiring, hgraph::Port<S>{wiring, own})
                                                      .erased(),
                                          true)) ||
                                        ...));
                 }(std::type_identity<typename parents<T>::type>{});
                 return whole;
             },
             [](hgraph::Wiring& wiring, const hgraph::WiringPortRef& own) {
                 return hgraph::wire<StructureGuard<S>>(wiring, hgraph::Port<S>{wiring, own}).erased();
             },
             key_ticks::watch_choice<S>,
             [](hgraph::Wiring& wiring, const hgraph::WiringPortRef& own) {
                 return hgraph::wire<HeldBack<S>>(wiring, hgraph::Port<S>{wiring, own}).erased();
             }});
        return true;
    }();
    static_cast<void>(once);
}
} // namespace detail

namespace detail {
/// The connection given as `port`, whose whole value a lifted call reads. Fails
/// where the graph does not know its struct.
template <class S>
const hgraph::WiringPortRef& whole_source(const hgraph::Port<S>& port, std::source_location where) {
    if (port.known() != nullptr) {
        not_carried(port.known(), where);
    }
    check_whole(port.own(), where);
    return port.own();
}
} // namespace detail

/// The connection of each whole value of the struct that `port`, declared as the
/// plain abstract struct `S`, was given, as a connection of `atomic` of that
/// struct: what a lifted call reads (TIME-9a, condition 2). Fails with
/// `struct.unknown` where the graph does not know one.
template <class S>
auto whole_port(hgraph::Wiring& wiring, const hgraph::Port<S>& port,
                std::source_location where = std::source_location::current()) {
    using Whole = hgraph::TS<detail::struct_of_schema_t<S>>;
    if (port.stands_for_none()) {
        return never<Whole>(wiring);
    }
    const auto& own = detail::whole_source(port, where);
    return hgraph::Port<Whole>{
        wiring, detail::struct_wiring(own.schema).whole(wiring, own, typeid(detail::struct_of_schema_t<S>))};
}

/// Whether `whole_port` of `port` gives nothing because the struct is valid and
/// not whole. A lifted call binds a default or a null for an invalid argument,
/// and is not made for this one (FN-11). It fails as `whole_port` does: C++ may
/// wire either first.
template <class S>
hgraph::Port<hgraph::TS<hgraph::Bool>> held_back_port(hgraph::Wiring& wiring, const hgraph::Port<S>& port,
                                                      std::source_location where = std::source_location::current()) {
    if (port.stands_for_none()) {
        return detail::stands_for_none(port.own()) ? never<hgraph::TS<hgraph::Bool>>(wiring)
                                                   : hgraph::wire<HeldBack<S>>(wiring, port);
    }
    const auto& own = detail::whole_source(port, where);
    return hgraph::Port<hgraph::TS<hgraph::Bool>>{wiring, detail::struct_wiring(own.schema).held_back(wiring, own)};
}

/// TIME-9a.3: only a collection with a whole value waits for its
/// incomplete children (FN-11). Its declared view omits derived fields.
template <class S>
hgraph::Port<detail::StructureState> structure_held_back_port(hgraph::Wiring& wiring, const hgraph::Port<S>& port,
                                                               std::source_location = std::source_location::current()) {
    using Flag = detail::StructureState;
    const auto given = port.given();
    if (!detail::is_whole(given)) {
        return never<Flag>(wiring);
    }
    const auto declared = hgraph::wire<StructureGuard<S>>(wiring, port);
    auto extra = detail::concrete_guard(wiring, hgraph::schema_descriptor<S>::ts_meta(), given);
    return hgraph::Port<Flag>{wiring, *detail::combine_guards(wiring, declared.erased(), std::move(extra))};
}

/// FN-12, TIME-1: this runs in the lifted call after FN-11 admission.
template <class E>
void check_structure_read(const E& state, std::source_location where) {
    if (detail::guard_state(state) == detail::unreadable) {
        unset_read("a list position has no value in a whole collection", where);
    }
}

/// FN-11, FN-12: wait for incomplete inputs, then read even a statically known match.
/// The node of `struct_test`: `held is S` of each whole value (EXPR-34.8).
template <class S, class V>
struct TestStruct {
    static constexpr auto name = "hgl.struct_test";

    static void eval(hgraph::In<"value", V> value, hgraph::Scalar<"hgl.caller", Caller> caller,
                     hgraph::Out<hgraph::TS<hgraph::Bool>> out) {
        if (fn_admitted(value)) {
            out.set(::hglrt::is_struct<S>(checked_whole(value, caller.value().where)));
        }
    }
};

/// The node of `struct_cast`: `held as S`, `R` the `S?` it gives (EXPR-34.9:
/// "at each tick the value where it is an S, and else null").
template <class S, class R, class Form, class V>
struct CastStruct {
    static constexpr auto name = "hgl.struct_cast";

    static void eval(hgraph::In<"value", V> value, hgraph::Scalar<"hgl.caller", Caller> caller,
                     hgraph::Out<Form> out) {
        if (fn_admitted(value)) {
            hglrt::publish(out, ::hglrt::as_struct<S, R>(checked_whole(value, caller.value().where)));
        }
    }
};

template <class S, class V>
auto struct_test(hgraph::Wiring& wiring, const hgraph::Port<V>& value, std::source_location where) {
    return hgraph::wire<TestStruct<S, V>>(wiring, value, Caller{where});
}
template <class S, class R, class Form, class V>
auto struct_cast(hgraph::Wiring& wiring, const hgraph::Port<V>& value, std::source_location where) {
    return hgraph::wire<CastStruct<S, R, Form, V>>(wiring, value, Caller{where});
}

/// GEN-39e.4: the plan proves the selector's type for this child.
/// Retarget the reference, keeping the producer edge at its real schema.
template <class Taken, class Given>
struct DispatchInput {
    static constexpr auto name = "hgl.dispatch_input";

    static void eval(hgraph::In<"selector", hgraph::REF<Given>, hgraph::InputValidity::Unchecked> selector,
                     hgraph::Out<hgraph::REF<Taken>> out) {
        out.set(selector.value().with_target_schema_unchecked(hgraph::schema_descriptor<Taken>::ts_meta()));
    }
};

template <class Taken, class Given>
hgraph::Port<Taken> dispatch_input(hgraph::Wiring& wiring, const hgraph::Port<Given>& selector) {
    // TYPE-3, GEN-39e.4-5: the SDK can dereference a narrowing.
    // For a parent or another base of the chosen leaf it requires the
    // ordinary atomic conversion to the parameter's bundle layout.
    const auto* given = hgraph::schema_descriptor<Given>::ts_meta()->value_schema;
    const auto* taken = hgraph::schema_descriptor<Taken>::ts_meta()->value_schema;
    if (!hgraph::TypeRegistry::instance().value_is_a(taken, given)) {
        return atomic_parent<Taken>(wiring, selector);
    }
    return hgraph::wire<DispatchInput<Taken, Given>>(wiring, selector).template as<Taken>();
}

/// TIME-9a.1, GEN-39a.4: a call of a dispatch has the struct that its declaration
/// gives, whatever struct the candidate's `result` has.
template <class S>
hgraph::Port<S> declared_result(hgraph::Wiring& wiring, const hgraph::Port<S>& result) {
    return {wiring, GivenSource{result.erased(), nullptr}};
}

/// GEN-6, GEN-39b: a plain success for a fallible public result.
template <class Public, class Own>
struct DispatchResult {
    static constexpr auto name = "hgl.dispatch_result";

    static void eval(hgraph::In<"value", Own, hgraph::InputValidity::Unchecked> input, hgraph::Out<Public> out) {
        // ERR-15: a composite may be valid before it has a whole value.
        if (auto held = whole_if_held(input)) {
            hglrt::publish(out, schema_value_t<Public>{std::move(*held)}, std::source_location::current());
        } else if (fn_valid(out)) {
            fn_invalidate(out);
        }
    }
};

template <class Public, class Own>
hgraph::Port<Public> dispatch_result(hgraph::Wiring& wiring, const hgraph::Port<Own>& input) {
    return hgraph::wire<DispatchResult<Public, Own>>(wiring, input);
}

// ---- Loss of a temporal condition or selector (CTRL-2, CTRL-13) ------------

namespace detail {

struct IfKey {
    static constexpr auto name = "hgl.if_key";

    static void eval(hgraph::In<"condition", hgraph::TS<hgraph::Bool>, hgraph::InputValidity::Unchecked> condition,
                     hgraph::Out<hgraph::TS<hgraph::Int>> out) {
        // hgraph keeps its child on an invalid key. Give loss its own key
        // so it stops the child even if the next condition has the old value.
        out.set(condition.valid() ? static_cast<hgraph::Int>(condition.value()) : hgraph::Int{-1});
    }
};

/// CTRL-2, CTRL-6: no scalar value is reserved. Even two different
/// unmatched selectors must restart the default branch.
template <class K>
struct SwitchKey {
    static constexpr auto name = "hgl.switch_key";

    static void eval(hgraph::In<"selector", hgraph::TS<K>, hgraph::InputValidity::Unchecked> selector,
                     hgraph::Out<hgraph::TS<hgraph::Optional<K>>> out) {
        if (selector.valid()) {
            out.set(selector.value());
        } else {
            out.set(hgraph::Null);
        }
    }
};

template <class S>
hgraph::SwitchBranchGraph absent_branch(hgraph::Wiring& wiring, std::span<const hgraph::WiringPortRef> inputs) {
    auto child = wiring.child_wiring();
    std::vector<const hgraph::TSValueTypeMetaData*> schemas;
    schemas.reserve(inputs.size());
    for (const auto& input : inputs) {
        schemas.push_back(input.schema);
    }
    std::optional<hgraph::WiringPortRef> result;
    if constexpr (!std::is_void_v<S>) {
        result = never<S>(child).erased();
    }
    return {{}, std::move(child).finish_subgraph(std::move(result), std::move(schemas))};
}

inline hgraph::WiringPortRef if_key(hgraph::Wiring& wiring, hgraph::WiringPortRef condition,
                                    std::vector<hgraph::SwitchBranchGraph>& branches) {
    for (auto& branch : branches) {
        branch.key = hgraph::Value{static_cast<hgraph::Int>(branch.key.view().checked_as<hgraph::Bool>())};
    }
    auto port = hgraph::Port<hgraph::TS<hgraph::Bool>>{wiring, std::move(condition)};
    return hgraph::wire<IfKey>(wiring, port).erased();
}

/// CTRL-2, CTRL-6: gives each branch its case as a key that may also be lost,
/// adds `lost`, the branch of a selector that has no value, and wires the key.
template <class K>
hgraph::WiringPortRef switch_key(hgraph::Wiring& wiring, const hgraph::Port<hgraph::TS<K>>& selector,
                                 std::vector<hgraph::SwitchBranchGraph>& branches, hgraph::SwitchBranchGraph lost) {
    using Key = keyed_form<hgraph::TS<hgraph::Optional<K>>>;
    for (auto& branch : branches) {
        branch.key = Key::whole(branch.key.view().template checked_as<K>());
    }
    lost.key = Key::whole(std::nullopt);
    branches.push_back(std::move(lost));
    return hgraph::wire<SwitchKey<K>>(wiring, selector).erased();
}

} // namespace detail

/// CTRL-2, CTRL-13: A missing condition retires the active branch and
/// withdraws its result. Both Boolean cases are supplied by the compiler.
template <class S>
hgraph::WiringPortRef if_(hgraph::Wiring& wiring, hgraph::WiringPortRef condition,
                          std::span<const hgraph::WiringPortRef> inputs, std::vector<hgraph::SwitchBranchGraph> branches) {
    auto key = detail::if_key(wiring, std::move(condition), branches);
    return hgraph::compiled::switch_(wiring, std::move(key), inputs, std::move(branches),
                                     detail::absent_branch<S>(wiring, inputs));
}

/// CTRL-2, CTRL-3: A missing condition also stops a branch of an outputless if.
inline void if_sink_(hgraph::Wiring& wiring, hgraph::WiringPortRef condition,
                     std::span<const hgraph::WiringPortRef> inputs, std::vector<hgraph::SwitchBranchGraph> branches) {
    auto key = detail::if_key(wiring, std::move(condition), branches);
    hgraph::compiled::switch_sink_(wiring, std::move(key), inputs, std::move(branches),
                                   detail::absent_branch<void>(wiring, inputs));
}

/// CTRL-2: publish loss as a distinct key that selects a silent child.
/// It must precede default handling, including the CTRL-6 failure branch.
template <class S, class K>
auto switch_(hgraph::Wiring& wiring, const hgraph::Port<hgraph::TS<K>>& selector,
             std::span<const hgraph::WiringPortRef> inputs, std::vector<hgraph::SwitchBranchGraph> branches,
             std::optional<hgraph::SwitchBranchGraph> fallback = {}) {
    auto key = detail::switch_key(wiring, selector, branches, detail::absent_branch<S>(wiring, inputs));
    if constexpr (std::is_void_v<S>) {
        hgraph::compiled::switch_sink_(wiring, std::move(key), inputs, std::move(branches), std::move(fallback));
    } else {
        return hgraph::compiled::switch_(wiring, std::move(key), inputs, std::move(branches), std::move(fallback));
    }
}

// ---- A child's owned result ----------------------------------------------

namespace detail {
// GEN-39e.4: a child can return the selector itself. The source still
// holds a polymorphic bundle, so the owned terminal must read its leaf
// before publishing it in the concrete layout.
template <class S>
inline constexpr bool reads_leaf = false;
template <native_struct T>
inline constexpr bool reads_leaf<hgraph::TS<T>> = true;

/// Publishes a child's result from a node of its own, for a result that passes
/// a boundary input through, or a view of one, where hgraph needs a terminal of
/// the child's. It propagates withdrawal of its source.
template <class S>
struct SelectedChildForward {
    static constexpr auto name = "hgl.selected_child_result";

    static void eval(hgraph::In<"source", S, hgraph::InputValidity::Unchecked> source,
                     hgraph::Out<S> out) {
        const auto& output = [&]() -> const hgraph::TSOutputView& {
            if constexpr (std::is_base_of_v<hgraph::TSOutputView, hgraph::Out<S>>) {
                return out;
            } else {
                return out.base();
            }
        }();
        if (source.valid()) {
            if constexpr (reads_leaf<S>) {
                publisher<S>::whole(out, checked_whole(source), std::source_location::current());
            } else {
                withdraw_lost(output, source.base());
                hglrt::detail::forward_change(output, source.base());
            }
        } else if (output.valid()) {
            static_cast<void>(output.begin_mutation(output.evaluation_time()).invalidate());
        }
    };
};
} // namespace detail

/// The graph construction context attached to `failure` (its graph identity,
/// `construction` phase and construction time), where `failure` or a nested
/// failure escaped graph construction (RUN-4, CRUN-6). Separate from
/// `carried_error(failure)->context` so an error's original context survives.
[[nodiscard]] std::optional<hgraph::ErrorContext> construction_context(const std::exception& failure);

namespace detail {
/// Whether `result` is a part of what an output designates: its path goes on
/// from a reference, as a field of what a selection gives does.
bool is_within_reference(const hgraph::WiringPortRef& result);

/// Whether `result`, a struct, a tuple or a fixed list made of separate
/// connections, has a part at any depth that a node of its own graph gives.
bool has_own_part(const hgraph::WiringPortRef& result);
} // namespace detail

/// Give a selected child's `source` result a child-owned terminal.
template <class S>
hgraph::Port<S> selected_child_result(hgraph::Wiring& wiring, hgraph::Port<S> source) {
    if constexpr (keyed_detail::is_dictionary_form<S>::value) {
        return keyed_detail::dictionary_result<true>(wiring, source);
    } else if constexpr (key_ticks::KeyTicks<S>::any) {
        return keyed_detail::parts_result(wiring, source);
    } else {
        return hgraph::wire<detail::SelectedChildForward<S>>(wiring, source).template as<S>();
    }
}

/// SET-1, CTRL-2: the connection `source`, a dictionary or one with a dictionary
/// in it, that a branch composed before the run gives. The branch before it may
/// have been a map whose children had no value yet, and hgraph leaves the keys of
/// such a result. The nodes of this library that give a dictionary drop them as
/// they start. Another node gets a result of the branch's own, which does. So
/// does a struct, a tuple or a list that the branch makes of its nodes' results:
/// a reader outside is told of a key without a value by such a node alone.
template <class S>
    requires(key_ticks::KeyTicks<S>::any)
hgraph::Port<S> selected_dictionary(hgraph::Wiring& wiring, hgraph::Port<S> source) {
    if (source.erased().is_structural_source() && detail::has_own_part(source.erased())) {
        return selected_child_result(wiring, source);
    }
    const auto* node = source.node();
    if (!node || detail::is_within_reference(source.erased())) {
        // A designation of a connection made outside the branch or in it.
        return source;
    }
    const auto* type = node->builder.type().schema();
    if (!type || !node->builder.output_endpoint().empty() || !type->output_endpoint_schema.empty()) {
        return source;
    }
    // hgraph writes a part of a node's output into the result of the `switch_`
    // too, and no node drops the keys for a part of it alone.
    if (source.path().empty()) {
        const auto name = type->name();
        // CTRL-13.5: keep the map's own window publications on the input of
        // a selected terminal. The switch can sample them on a restart.
        if (type->output_schema != hgraph::schema_descriptor<S>::ts_meta() ||
            (name == keyed_detail::published_map_entries_name && !type->output_schema->contains_window()) ||
            name == keyed_detail::dictionary_result_name || name == keyed_detail::parts_result_name) {
            return source;
        }
    }
    return selected_child_result(wiring, source);
}

// ---- The sample of a selected branch (CTRL-13 to CTRL-15) -----------------

namespace detail {
/// CTRL-13.2, CTRL-13.3: notes on the link of `output`, which forwards, and on each
/// that follows it, that it had its source before the cycle. Called before a sample
/// of that source, after which hgraph's record is the one of a first source:
/// `resample_current` (`target_link.cpp`) clears what the link held. A link that was
/// given its source in the cycle is left as it is, and so is told apart
/// (`shown_before`).
void note_held(const hgraph::TSOutputView& output);

/// [`round_window`] without the type of its ports.
hgraph::WiringPortRef round_window(hgraph::Wiring& wiring, hgraph::WiringPortRef source);

/// [`selected_result`] without the types of its ports: `result` is the
/// connection `index` of those that `selection` gives, or a child of it.
hgraph::WiringPortRef selected_result(hgraph::Wiring& wiring, hgraph::WiringPortRef selector,
                                      hgraph::WiringPortRef selection, hgraph::WiringPortRef result, i64 index);

/// [`branch_result`] without the type of its port. Whether hgraph passes only
/// the designation of `result` on.
bool branch_result(hgraph::Wiring& wiring, const hgraph::WiringPortRef& result, i64 index);
} // namespace detail

/// GEN-39g, TYPE-11: give a layout its own terminal while keeping a
/// window's samples and departure schedule at their original endpoint. `S` is
/// a window or has one in it, at any depth.
template <class S>
hgraph::Port<S> round_window(hgraph::Wiring& wiring, const hgraph::Port<S>& source) {
    return hgraph::Port<S>{wiring, detail::round_window(wiring, source.erased())};
}

/// CTRL-13: "In that cycle the connection samples a result that holds a value.
/// It ticks once with the value held and wakes its active readers, whether or
/// not the result publishes then, and also where both branches give the same
/// connection." hgraph's `switch_` forwards to what its branch gives and has
/// no tick where the next branch gives the same endpoint. This gives
/// `selection`, the connection of such a selection over `selector`, with that
/// sample. It stays the endpoint selected: its publications pass as they are,
/// and a `ref` reader sees no new designation in the sample (TIME-10).
template <class K, class S>
hgraph::Port<S> selected_result(hgraph::Wiring& wiring, const hgraph::Port<K>& selector,
                                const hgraph::Port<S>& selection) {
    return hgraph::Port<S>{wiring, detail::selected_result(wiring, selector.erased(), selection.erased(),
                                                           selection.erased(), 0)};
}

/// CTRL-14: [`selected_result`] for a selection that gives several connections,
/// each of which "follows the binding selected as the `if`'s value follows its
/// branch's result, with the same sample".
template <class K, class S>
hgraph::Port<S> selected_results(hgraph::Wiring& wiring, const hgraph::Port<K>& selector,
                                 const hgraph::Port<S>& selection) {
    return [&]<std::size_t... I>(std::index_sequence<I...>) {
        return hgraph::Port<S>{
            wiring, hgraph::WiringPortRef::structural_source(
                        hgraph::schema_descriptor<S>::ts_meta(),
                        {detail::selected_result(wiring, selector.erased(), selection.erased(),
                                                 selection_reference(field_port<I>(selection)).erased(),
                                                 static_cast<i64>(I))...})};
    }(std::make_index_sequence<detail::field_count<S>>{});
}

/// CTRL-13: "Where a branch's result is the value of another `if`, as with
/// `else if`, a tick of that value, its sample included, passes through the
/// outer `if` once". Gives `result`, the connection `index` that a branch gives,
/// and has a sample of it reach the selection around where hgraph passes only
/// its designation on.
///
/// EXPR-7: a result may also be a part of such a value, as in `selected.bid`.
/// hgraph follows the path of a branch's result through bundles and fixed lists
/// and not through a reference. Such a part is given by a reference of its own.
template <class S>
hgraph::Port<S> branch_result(hgraph::Wiring& wiring, hgraph::Port<S> result, i64 index = 0) {
    if constexpr (detail::holds_abstract<S>) {
        const auto& own = result.own();
        detail::branch_result(wiring, own, index);
        if (!detail::is_within_reference(own)) {
            return result;
        }
        auto& types = hgraph::TypeRegistry::instance();
        auto reference =
            hgraph::graph_wiring_detail::adapt_source_for_input(wiring, types.ref(own.schema), own);
        reference.schema = own.schema;
        return hgraph::Port<S>{wiring, GivenSource{std::move(reference), result.facts()}};
    }
    detail::branch_result(wiring, result.erased(), index);
    if (detail::is_within_reference(result.erased())) {
        return selection_reference(result).template as<S>();
    }
    return result;
}

namespace detail {
/// The name of the node that holds what a capture gives (ERR-7, ERR-8).
inline constexpr const char* capture_result_name = "hgl.capture_result";

/// [`has_own_ticks`] without the type of its port.
bool has_own_ticks(const hgraph::WiringPortRef& port);
} // namespace detail

/// CTRL-13, ERR-8: whether `port` may tick, or keep its value, where what it
/// designates does not: the result of a selection has its samples, and the
/// `.value` of a capture outlives the part. True where that is not known, as
/// for a child graph's own input.
template <class S>
bool has_own_ticks(const hgraph::Port<S>& port) {
    return detail::has_own_ticks(port.erased());
}

// ---- A selector no case has (CTRL-6) --------------------------------------

namespace detail {
/// Fails with `switch.unmatched` for the selector `key` of a `switch` that
/// no case has (CTRL-6).
template <class K>
[[noreturn]] void unmatched(const K& key, std::source_location where) {
    fail(codes::switch_unmatched, "no case of the `switch` has the value " + hglrt::text_of(key), where);
}

/// ERR-8.5: `failing`, the node of an unmatched branch that stands for its
/// result, is about to fail. The captured part around it, if any, notes that
/// where its own result comes from that selection (capture.cpp).
void note_unmatched(const hgraph::NodeView& failing, hgraph::DateTime now);

/// Whether `node` is wired in a branch, at any depth, of the selection that
/// `reader`, an input, is given the result of.
bool is_in_selection_read(const hgraph::NodeView& node, const hgraph::TSInputView& reader, hgraph::DateTime now);
} // namespace detail

/// The node of the branch a `switch` with no `default` selects where no
/// case has the selector's value, in a `switch` whose branches give a
/// connection of `S`: given the selector, it fails when it is evaluated,
/// as the branch starts.
template <class K, class S>
struct Unmatched {
    static constexpr auto name = detail::unmatched_name;

    static void eval(hgraph::In<"key", hgraph::TS<hgraph::Optional<K>>> key, hgraph::Scalar<"hgl.caller", Caller> caller,
                     hgraph::NodeView node, hgraph::DateTime now, [[maybe_unused]] hgraph::Out<S> out) {
        detail::note_unmatched(node, now);
        detail::unmatched(key.value().value().template checked_as<K>(), caller.value().where);
    }
};

/// [`Unmatched`] in a `switch` whose branches give nothing.
template <class K>
struct UnmatchedSink {
    static constexpr auto name = detail::unmatched_name;

    static void eval(hgraph::In<"key", hgraph::TS<hgraph::Optional<K>>> key, hgraph::Scalar<"hgl.caller", Caller> caller) {
        detail::unmatched(key.value().value().template checked_as<K>(), caller.value().where);
    }
};

/// CTRL-6: "An unmatched selector uses default or fails." The branch a
/// `switch` over a connection with no `default` is given, whose branches
/// give a connection of `S`: it fails once it is selected, given the
/// selector `key`, and its connection never ticks.
template <class K, class S>
hgraph::Port<S> unmatched(hgraph::Wiring& wiring, hgraph::Port<hgraph::TS<hgraph::Optional<K>>> key,
                           std::source_location where = std::source_location::current()) {
    return hgraph::wire<Unmatched<K, S>>(wiring, key, Caller{where});
}

/// [`unmatched`] in a `switch` whose branches give nothing.
template <class K>
void unmatched_sink(hgraph::Wiring& wiring, hgraph::Port<hgraph::TS<hgraph::Optional<K>>> key,
                    std::source_location where = std::source_location::current()) {
    hgraph::wire<UnmatchedSink<K>>(wiring, key, Caller{where});
}

// ---- Keeping a child-hosting node whose children hold a sink (FN-3) -------

namespace detail {
/// Reads a child-hosting node's output with a passive unchecked input and no
/// output so hgraph keeps the host and its child graphs even when nothing else
/// reads its result (FN-3, hgl_spec#643).
template <class S>
struct Keep {
    static constexpr auto name = "hgl.keep";

    static void eval(hgraph::In<"value", S, hgraph::InputActivity::Passive, hgraph::InputValidity::Unchecked>) {}
};
} // namespace detail

/// FN-3: attaches one passive no-output reader to `port` in `wiring` so hgraph
/// keeps a child-hosting node (`switch_`, `try_except_`, `map_`, `reduce_`)
/// whose child holds a sink, whether or not anything reads `port`. Returns
/// `port`.
template <class S>
hgraph::Port<S> keep(hgraph::Wiring& wiring, hgraph::Port<S> port) {
    hgraph::wire<detail::Keep<S>>(wiring, port);
    return port;
}

} // namespace hglrt
