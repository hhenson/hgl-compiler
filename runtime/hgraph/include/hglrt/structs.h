// The temporal form of a struct and of a tuple (TYPE-9: "Temporalization
// recursively maps tuples/structs to child fields"), and of an atomic struct
// (TYPE-9: "`atomic<V>` stops expansion at a complete ordinary V").
//
// A struct the compiler writes is a plain aggregate (collections.h); beside
// it the compiler writes `hgraph::native_bundle<S>`, its nominal schema and
// its members, so that hgraph's `NativeTSB<S>` is its temporal form: a
// nominal bundle whose whole value is the struct, a child endpoint for each
// field. A tuple is hgraph's structural bundle, `UnNamedTSB`, a child for
// each position, named by its position. An atomic struct is `TS<S>`, one
// endpoint whose value is the whole struct.
//
// What the generated code reads of these and publishes to them is here: a
// child's view (`child`) and a child's port in a graph (`field_port`), a
// connection with one child replaced (`replaced_field`, EXPR-15), the
// whole value read checked (`checked_whole`), a publication of a whole value
// or of a delta (`publish`), a field of an atomic struct's connection
// (`atomic_field`), one of an entry of an atomic dictionary (`atomic_entry`),
// and each form's `endpoint_read` (endpoints.h): its delta
// (TYPE-16), `all_valid` (TIME-9) and the whole value it holds, where it
// can be read whole (`held`).
#pragma once

#include <hglrt/calls.h>
#include <hglrt/checked.h>
#include <hglrt/collections.h>
#include <hglrt/endpoints.h>
#include <hglrt/failure.h>
#include <hglrt/given.h>
#include <hglrt/key_parts.h>
#include <hglrt/list_endpoints.h>
#include <hglrt/nullables.h>
#include <hglrt/traces.h>
#include <hglrt/value_text.h>
#include <hglrt/values.h>

#include <hgraph/types/generated.h>
#include <hgraph/types/metadata/type_realization.h>
#include <hgraph/types/native_bundle.h>
#include <hgraph/types/value/value_builder.h>

#include <algorithm>
#include <array>
#include <bit>
#include <concepts>
#include <cstddef>
#include <cstdint>
#include <functional>
#include <optional>
#include <source_location>
#include <string>
#include <string_view>
#include <tuple>
#include <type_traits>
#include <unordered_map>
#include <utility>
#include <variant>
#include <vector>

namespace hglrt::keyed_detail {
/// The key that hgraph stores becomes an equal one (keyed.h, TYPE-25.5).
template <class K, class Held>
bool take_key(const Held& held, const K& wanted);
} // namespace hglrt::keyed_detail

// TYPE-3, TYPE-9: map the ordinary HGL class at the C++ boundary just as
// nullables.h maps an optional. The endpoint and nested fields contain
// HGraph's polymorphic bundle. Only an ordinary HGL read needs the C++
// constructor corresponding to the active bundle schema.
template <hglrt::abstract_value A>
struct hgraph::native_value_detail::std_container<A> : std::true_type {};

template <hglrt::abstract_value A>
struct hgraph::native_value_detail::container<A> {
    using Reader = A (*)(const ValueView&);

    static auto& readers() {
        static std::unordered_map<const ValueTypeMetaData*, Reader> constructors;
        return constructors;
    }

    /// `take_key` of a key of the type `A`, for each struct with such keys in it
    /// that `A` can be: given the struct as hgraph stores it and the value.
    using Taker = bool (*)(const ValueView&, const A&);

    static auto& takers() {
        static std::unordered_map<const ValueTypeMetaData*, Taker> known;
        return known;
    }

    // The canonical exact binding has only the declared fields. An owning
    // value needs the closed union of all registered descendants.
    static void resolve(resolved_type& type) {
        type.binding = value_type_for_wiring(type.schema);
    }

    static Value pack(const A& value) {
        return Value{resolved<A>().binding, value.held_->bundle_().view()};
    }

    static A unpack(const ValueView& value) {
        const auto leaf = value.concrete();
        return readers().at(leaf.schema())(leaf);
    }
};

// TYPE-9: a concrete aggregate can itself contain a polymorphic field.
// Give BundleBuilder the owning layout with those fields realized too.
template <hgraph::NativeBundleValue S>
    requires hglrt::written_struct<S>
struct hgraph::native_value_detail::container<S> {
    static void resolve(resolved_type& type) {
        type.binding = value_type_for_wiring(type.schema);
    }
};

// TYPE-9: an atomic tuple uses the SDK's tuple packer. Its destination
// must include the same leaf alternatives as its mapped elements.
template <class... E>
    requires (hgraph::NativeMappedValue<E> || ...)
struct hgraph::native_value_detail::container<std::tuple<E...>>
    : hgraph::native_value_detail::tuple_container<std::tuple<E...>, E...> {
    static void resolve(resolved_type& type) {
        type.binding = value_type_for_wiring(type.schema);
    }
};

// TYPE-9, TYPE-10: the SDK's compact list builder already resolves E.
// Its final copy also needs a fixed-size destination with that layout.
template <hgraph::NativeMappedValue E, std::size_t N>
struct hgraph::native_value_detail::container<std::array<E, N>>
    : hgraph::native_value_detail::list_container<std::array<E, N>, E> {
    static void resolve(resolved_type& type) {
        list_container<std::array<E, N>, E>::resolve(type);
        type.binding = value_type_for_wiring(type.schema);
    }

    static std::array<E, N> unpack(const ValueView& value) {
        const auto list = value.as_list();
        if (list.size() != N) {
            throw std::logic_error("fixed list extent mismatch");
        }
        return [&]<std::size_t... I>(std::index_sequence<I...>) {
            return std::array<E, N>{unbox<E>(list.at(I))...};
        }(std::make_index_sequence<N>{});
    }
};

namespace hglrt {

/// GEN-39e.4: a concrete implementation can read a polymorphic source
/// directly. Read the active bundle before decoding the concrete layout,
/// as for a parent below. A concrete source is already its own leaf.
template <hgraph::NativeBundleValue S>
    requires written_struct<S> && (!abstract_value<S>)
struct endpoint_read<hgraph::TS<S>> {
    using delta_type = S;

    template <class E>
    static S delta(const E& endpoint) {
        const auto& view = detail::viewed(endpoint);
        if constexpr (requires { view.base().value().concrete(); }) {
            return view.base().value().concrete().template checked_as<S>();
        } else if constexpr (requires { view.value().concrete(); }) {
            return view.value().concrete().template checked_as<S>();
        } else {
            return view.value();
        }
    }
};

/// TYPE-3, TYPE-16: HGraph exposes the leaf on a TS read. Its delta and
/// whole value are both that leaf, through the ordinary parent interface.
template <abstract_value A>
struct endpoint_read<hgraph::TS<A>> {
    using delta_type = A;

    template <class E>
    static A atomic_value(const E& endpoint) {
        using Mapping = hgraph::native_value_detail::container<A>;
        const auto& view = detail::viewed(endpoint);
        if constexpr (requires { view.base(); }) {
            return Mapping::unpack(view.base().value());
        } else {
            return Mapping::unpack(view.value());
        }
    }

    template <class E>
    static A delta(const E& endpoint) {
        return atomic_value(endpoint);
    }
};

namespace detail {

/// TYPE-3: instantiate one reader for each ordinary parent of a leaf,
/// including through intermediate parents. Register the leaf with HGraph
/// before graph realization, even if its first construction is in a hook.
template <class S, class A>
inline const bool bundle_reader = [] {
    using Mapping = hgraph::native_value_detail::container<A>;
    Mapping::readers().emplace(hgraph::scalar_descriptor<S>::value_meta(),
                               +[](const hgraph::ValueView& leaf) -> A { return leaf.checked_as<S>(); });
    if constexpr (holds_key_parts<S>) {
        Mapping::takers().emplace(
            hgraph::scalar_descriptor<S>::value_meta(), +[](const hgraph::ValueView& leaf, const A& wanted) {
                using Interface = std::remove_cvref_t<decltype(*wanted.held_)>;
                const auto* of = dynamic_cast<const held_as<Interface, S>*>(wanted.held_.get());
                return of != nullptr && keyed_detail::take_key<S>(leaf, of->held_);
            });
    }
    return true;
}();

template <class S>
void register_leaf() {
    if constexpr (hgraph::NativeBundleValue<S>) {
        []<class... A>(std::tuple<A...>*) {
            (static_cast<void>(bundle_reader<S, A>), ...);
        }(static_cast<typename parents<S>::type*>(nullptr));
    }
}

/// Only structs with a bundle schema can cross the temporal boundary.
/// Ordinary value code also has classes for unsupported temporal forms.
template <class S>
hgraph::Value leaf_bundle(const S& value) {
    if constexpr (hgraph::NativeBundleValue<S>) {
        return hgraph::Value{value};
    } else {
        throw std::logic_error("struct has no nominal bundle");
    }
}

/// The fields of a bundle schema `S`: a struct's `NominalTSB` or a tuple's
/// `UnNamedTSB`, each a `hgraph::Field` of its name and its schema.
template <class S>
struct bundle_schema : std::false_type {};
template <class T, class... F>
struct bundle_schema<hgraph::NominalTSB<T, F...>> : std::true_type {
    using fields = std::tuple<F...>;
};
template <class... F>
struct bundle_schema<hgraph::UnNamedTSB<F...>> : std::true_type {
    using fields = std::tuple<F...>;
};
// A `V?`'s form is hgraph's bundle of a mark and a V, and no tuple of HGL's.
// Its two parts are reached as a bundle's are.
template <class S>
struct bundle_schema<null_or<S>> : std::false_type {
    using fields = std::tuple<hgraph::Field<"null", hgraph::TS<hgraph::Bool>>, hgraph::Field<"held", S>>;
};

template <class S>
inline constexpr bool tuple_schema = false;
template <class... F>
inline constexpr bool tuple_schema<hgraph::UnNamedTSB<F...>> = true;

/// True where `S` is a struct's or a tuple's schema.
template <class S>
concept bundle = bundle_schema<S>::value;

/// The `I`-th field of the bundle schema `S`.
template <std::size_t I, class S>
using field_of = std::tuple_element_t<I, typename bundle_schema<S>::fields>;

/// How many fields the bundle schema `S` has.
template <class S>
inline constexpr std::size_t field_count = std::tuple_size_v<typename bundle_schema<S>::fields>;

/// The members of the struct `T` and of its delta, `delta_t<T>`, each a
/// pointer to a member in the order of its fields (collections.h).
template <class T>
inline constexpr auto& members_of = fields<T>::members;
template <class T>
inline constexpr auto& delta_members_of = fields<delta_t<T>>::members;

/// Whether the bundle schema `S` of a field is one of a field that may be left
/// out (`omitted_value`).
template <class S>
inline constexpr bool is_omitted_value = false;
template <class S>
inline constexpr bool is_omitted_value<omitted_value<S>> = true;

/// The schema of the `I`-th field of a struct's nominal bundle.
template <std::size_t I, class S>
struct nominal_field;
template <std::size_t I, hgraph::fixed_string Namespace, hgraph::fixed_string Name, bool Abstract, class Parents,
          class Arguments, class... F>
struct nominal_field<I, hgraph::NominalBundle<Namespace, Name, Abstract, Parents, Arguments, F...>> {
    using type = typename std::tuple_element_t<I, std::tuple<F...>>::schema;
};

/// Whether the `I`-th field of the struct `T` is a `V?` of a V that is no
/// ordinary value type, an atomic or a window (TYPE-5, TYPE-14): its child has
/// the form of V, and a null in the struct says that it was left out. Its C++
/// type does not say so: that of `atomic<W?>?` is `atomic<W?>`'s.
template <class T, std::size_t I>
consteval bool may_be_left_out() {
    if constexpr (requires { typename hgraph::native_bundle<T>::schema; }) {
        return is_omitted_value<typename nominal_field<I, typename hgraph::native_bundle<T>::schema>::type>;
    } else {
        return false;
    }
}

/// Whether the `I`-th field of the struct `T`, of the schema `S`, is optional
/// (TYPE-4: "a nullable type, `atomic<T?>`"), and so null in the whole value
/// where its child is not valid (TIME-1, TIME-9).
template <class T, std::size_t I, class S>
inline constexpr bool optional_field =
    nullable_schema<S>::value || whole_optional_schema<S>::value || may_be_left_out<T, I>();

/// Whether `all_valid` asks the child endpoint `view` (TIME-9: "one level
/// deep, an optional child aside: one whose type is `T?` ... is not
/// asked"): whether it is valid, or true for an optional one.
template <class E>
bool asked_valid(const E& view) {
    return nullable_schema<schema_of<E>>::value || fn_valid(view);
}

/// The whole value of the child endpoint `view`, which can be read so.
template <class E>
auto value_of(const E& view);

/// The name of the `I`-th field of the struct whose delta `D` is.
template <std::size_t I, class D>
inline constexpr std::string_view field_name = type_named<D>::fields[I];

/// Calls `visit` with the removed parts and their allowed names or bounds (TYPE-16i).
template <struct_change D, class Visit>
decltype(auto) visit_removed(const D& change, const Visit& visit) {
    std::span<const std::string_view> fields;
    if constexpr (requires { type_named<D>::fields; }) {
        fields = type_named<D>::fields;
    }
    return visit(change.removed_, fields);
}

template <class T, class... D, class Visit>
decltype(auto) visit_removed(const tuple_delta<T, D...>& change, const Visit& visit) {
    return visit(change.removed, sizeof...(D));
}

/// Reports an unknown removed part at publication (TYPE-16i.4–5).
template <class D>
void check_removed(const D& change, std::source_location where) {
    visit_removed(change, [&](const auto& removed, auto allowed) { no_strangers(removed, allowed, where); });
}

/// Whether a delta names an unknown removed part (TYPE-16i.4–5).
template <class D>
bool has_unknown_removed(const D& change) {
    return visit_removed(change, [](const auto& removed, auto allowed) {
        return first_stranger(removed, allowed) != nullptr;
    });
}

/// The `I`-th part of `change`, the delta of a struct or of a tuple with
/// positions: an optional, null where the part has no update (TYPE-16c).
template <std::size_t I, class D>
auto& part_of(D& change) {
    if constexpr (is_tuple_delta<std::remove_const_t<D>>::value) {
        return std::get<I>(change.updated);
    } else {
        return change.*std::get<I>(members_of<std::remove_const_t<D>>);
    }
}

/// What `delta_check` asks of the field `I`, of the form `F`, of what an evaluation
/// holds: nothing where no size in it matters.
template <std::size_t I, class F, class E>
auto checked_field(const E& at) {
    if constexpr (std::is_same_v<E, not_held> || !can_resize<F>) {
        return not_held{};
    } else {
        return at.template own_child<I>();
    }
}

/// A struct's or a tuple's own parts, and then what the delta of each names.
template <class S>
    requires bundle<S>
struct delta_check<S> {
    template <class E, class D>
    static void of(const E& at, const D& delta, std::source_location where) {
        if constexpr (field_count<S> != 0) {
            check_removed(delta, where);
            [&]<std::size_t... I>(std::index_sequence<I...>) {
                (
                    [&] {
                        if (const auto& part = part_of<I>(delta); part.has_value()) {
                            using F = typename field_of<I, S>::schema;
                            delta_check<F>::of(checked_field<I, F>(at), *part, where);
                        }
                    }(),
                    ...);
            }(std::make_index_sequence<field_count<S>>{});
        } else if constexpr (!std::is_same_v<D, schema_value_t<S>>) {
            check_removed(delta, where);
        }
    }
};

/// A nullable's V: a null names no part.
template <class S>
struct delta_check<null_or<S>> {
    template <class E, class D>
    static void of(const E& at, const D& delta, std::source_location where) {
        if (delta.value.has_value()) {
            delta_check<S>::of(checked_field<1, S>(at), *delta.value, where);
        }
    }
};

/// Whether `change` removes its `I`-th part (TYPE-16i).
template <std::size_t I, class D>
bool removes_part(const D& change) {
    if constexpr (is_tuple_delta<D>::value) {
        return change.removed.contains(static_cast<i64>(I));
    } else {
        return change.removed_.contains(str{field_name<I, D>});
    }
}

/// Whether `change` removes any part.
template <class D>
bool removes_any(const D& change) {
    if constexpr (is_tuple_delta<D>::value) {
        return !change.removed.empty();
    } else {
        return !change.removed_.empty();
    }
}

/// CTRL-13: where `whole` is what a runtime selection gives (control.h), the
/// `child` of what it selects, with the same samples. Nothing for another port.
std::optional<hgraph::WiringPortRef>
selected_child(hgraph::Wiring& wiring, const hgraph::WiringPortRef& whole,
               const std::function<hgraph::WiringPortRef(hgraph::WiringPortRef)>& child);

// EXPR-7, FN-16, TIME-10: a path through a REF to a tuple must follow
// the selected tuple's own children. Projecting several positions through
// the SDK's value view can leave a ref reader attached to a stable
// intermediate bundle even as the selected entry changes (MAP-2).
template <std::size_t I, class S>
struct TupleChildReference {
    static constexpr auto name = "hgl.tuple_child_reference";
    using ChildSchema = typename field_of<I, S>::schema;

    static const Endpoint& structural_origin(const Endpoint& input) { return input.parts.at(I); }

    static void eval(hgraph::In<"parent", hgraph::REF<S>, hgraph::InputValidity::Unchecked> parent,
                     hgraph::Out<hgraph::REF<ChildSchema>> out) {
        // MAP-8: an absent split has no designation to publish.
        if (!parent.valid()) {
            if (out.valid()) {
                static_cast<void>(out.begin_mutation(out.evaluation_time()).invalidate());
            }
            return;
        }
        const auto reference = parent.value();
        // A structural tuple already carries a reference per position.
        // For a single output, take its child endpoint without reading it.
        hgraph::TimeSeriesReference child;
        if (reference.is_non_peered()) {
            child = reference[I];
        } else if (reference.is_peered()) {
            auto target = reference.target_output().view(out.evaluation_time()).indexed_child_at(I);
            if (target.bound()) {
                child = hgraph::TimeSeriesReference{target};
            }
        }
        if (!out.valid() || !(out.value().template checked_as<hgraph::TimeSeriesReference>() == child)) {
            out.set(child);
        }
    }
};

} // namespace detail

/// A struct's value is its aggregate, and a tuple's a `std::tuple` of its
/// positions' values (TYPE-9). A generic struct applied to an atomic has the
/// value of the struct applied to what the atomic holds (`applied`).
template <class T, class... F>
struct schema_value<hgraph::NominalTSB<T, F...>> {
    using type = held_t<detail::bundle_origin_t<T>>;
};
template <class... F>
struct schema_value<hgraph::UnNamedTSB<F...>> {
    using type = std::tuple<schema_value_t<typename F::schema>...>;
};

/// The view of the `I`-th field of `view`, an input or an output of a
/// struct or a tuple (TIME-1: "A child of a collection ... a field ... is an
/// endpoint whether or not it is valid"): hgraph's view of that child, of
/// the field's schema, which the natives of endpoints.h take as they take
/// any endpoint. A writer takes a part of its output here before it writes to
/// it, so this is where a part with no value is noted as such (END-3,
/// CTRL-13.2). A struct, a tuple and a fixed list answer by their own parts, and
/// a growing list is noted by its writer.
template <std::size_t I, class E>
auto child(const E& view) {
    using S = schema_of<E>;
    static_assert(detail::bundle<S> || detail::null_or_schema<S>::value,
                  "hglrt::child: a field of a struct, a position of a tuple or a part of a nullable");
    constexpr auto name = detail::field_of<I, S>::name_sv;
    if constexpr (requires { view.template own_child<I>(); }) {
        // TIME-7: a part of what an evaluation holds (part_writes.h).
        return view.template own_child<I>();
    } else if constexpr (requires { view.view().template own_child<I>(); }) {
        using V = decltype(view.view().template own_child<I>());
        return view.present() ? Child<V>{view.view().template own_child<I>()} : Child<V>{};
    } else if constexpr (detail::is_child<E>::value) {
        using V = decltype(view.view().template field<name>());
        if (!view.present()) {
            return Child<V>{};
        }
        return Child<V>{view.view().template field<name>()};
    } else {
        auto part = view.template field<name>();
        using Part = typename detail::field_of<I, S>::schema;
        if constexpr (!detail::bundle<Part> && !detail::list_schema<Part>::value) {
            if constexpr (std::is_base_of_v<hgraph::TSOutputView, decltype(part)>) {
                detail::remember_first_value(part);
            } else if constexpr (requires { part.base(); }) {
                // The typed output of a set, a dictionary or a window holds hgraph's view.
                using Held = std::remove_cvref_t<decltype(part.base())>;
                if constexpr (std::is_base_of<hgraph::TSOutputView, Held>::value) {
                    detail::remember_first_value(part.base());
                }
            }
        }
        return part;
    }
}

/// The connection of the `I`-th field of `port`, a connection of a struct or
/// a tuple (EXPR-7, TYPE-9: "Temporalization recursively maps tuples/structs
/// to child fields"): the child's own output, which ticks where that child
/// publishes and not where a sibling does. It is the projection hgraph's
/// own makes of a bundle's field (`subgraph_wiring_detail::tsb_field_ref`,
/// which only its heavier front end, `graph_wiring.h`, holds), for each kind
/// of source a port may have.
template <std::size_t I, class S>
hgraph::Port<typename detail::field_of<I, S>::schema> field_port(const hgraph::Port<S>& port) {
    using Field = typename detail::field_of<I, S>::schema;
    // TIME-9a.1: a part has the struct it was given.
    if constexpr (detail::holds_abstract<S>) {
        const auto* declared = hgraph::schema_descriptor<S>::ts_meta();
        if (port.facts() != nullptr || detail::is_given(port.own(), declared)) {
            return detail::given_port<Field>(port.wiring(), detail::given_child(port.given(), I, declared));
        }
    }
    // MAP-2, MAP-8, END-10: split_reference presents a REF<S> as a Port<S>.
    // Follow it through every position, including the leaf. Projecting the
    // leaf through the value view gives an absent entry a valid empty REF.
    if constexpr (detail::tuple_schema<S>) {
        if (port.node() && port.path().empty() && port.output_kind() == hgraph::GraphEdgeSourceKind::Output) {
            const auto* type = port.node()->builder.type().schema();
            if (type && type->output_schema == hgraph::schema_descriptor<hgraph::REF<S>>::ts_meta()) {
                auto& wiring = port.checked_wiring();
                const auto child = [&wiring](const hgraph::Port<S>& whole) {
                    return ::hglrt::shared_node<detail::TupleChildReference<I, S>>(wiring, whole).template as<Field>();
                };
                // CTRL-13: the child has the samples of a selection's result.
                if (auto selected = detail::selected_child(wiring, port.erased(), [&](hgraph::WiringPortRef whole) {
                        return child(hgraph::Port<S>{wiring, std::move(whole)}).erased();
                    })) {
                    return hgraph::Port<Field>{wiring, std::move(*selected)};
                }
                return child(port);
            }
        }
    }
    const hgraph::TSValueTypeMetaData* schema = hgraph::schema_descriptor<Field>::ts_meta();
    return hgraph::Port<Field>{
        port.wiring(),
        detail::projected_child(port.erased(), I, schema, "hglrt::field_port: the connection is not bound")};
}

/// A held result read as its nullable (ERR-15). A node, a source or a lifted
/// call publishes a result as a bundle, the outcome whole at position 0 and as
/// its nullable at the last one, and `Forms` is a `std::tuple` of the bundles
/// that such a producer of this result has. Where `whole` is that first field,
/// the read is the last one, as a call that takes the nullable is given, so
/// that a consumer of either has equal inputs (FN-3). Of any other connection
/// the read is the node `Reader`.
template <class Reader, class Forms, class S>
auto result_nullable(hgraph::Wiring& wiring, const hgraph::Port<S>& whole) {
    using Read = decltype(::hglrt::shared_node<Reader>(wiring, whole));
    std::optional<Read> published;
    const auto take = [&]<class Form>(std::type_identity<Form>) {
        constexpr std::size_t last = detail::field_count<Form> - 1;
        if constexpr (std::is_same_v<typename detail::field_of<last, Form>::schema, typename Read::schema>) {
            const auto* type = whole.node()->builder.type().schema();
            if (type != nullptr && type->output_schema == hgraph::schema_descriptor<Form>::ts_meta()) {
                published = field_port<last>(hgraph::Port<Form>{wiring, whole.node(), std::vector<std::size_t>{}});
            }
        }
    };
    if (whole.node() != nullptr && whole.path() == std::vector<std::size_t>{0} &&
        whole.output_kind() == hgraph::GraphEdgeSourceKind::Output) {
        [&]<class... Form>(std::type_identity<std::tuple<Form...>>) {
            (take(std::type_identity<Form>{}), ...);
        }(std::type_identity<Forms>{});
    }
    return published ? *std::move(published) : ::hglrt::shared_node<Reader>(wiring, whole);
}

/// `whole` with its `I`-th field from `part`, a new connection of a struct
/// or a tuple (EXPR-15: "`point.x = price` rebinds `point` to a new
/// connection, which is `point` with its `x` from `price`"): a structural
/// port whose children are `whole`'s own, each still that child's own
/// connection (`field_port`), and `part` in place of the `I`-th. No node is
/// made, and `whole` itself is unchanged: what read it before keeps it.
template <std::size_t I, class S>
hgraph::Port<S> replaced_field(const hgraph::Port<S>& whole,
                               const hgraph::Port<typename detail::field_of<I, S>::schema>& part) {
    if constexpr (detail::holds_abstract<S>) {
        // TIME-9a.1: `shape.name = name` leaves a `Round` a `Round`, with every
        // field that `Shape` does not declare.
        if (auto made = detail::replaced_given_child(whole.given(), I, own_source(part),
                                                     hgraph::schema_descriptor<S>::ts_meta())) {
            return hgraph::Port<S>{whole.wiring(), std::move(*made)};
        }
    }
    std::vector<detail::child_source_t<S>> children;
    children.reserve(detail::field_count<S>);
    // A fold over the positions: each is `part` at `I`, and `whole`'s
    // own child at any other.
    [&]<std::size_t... J>(std::index_sequence<J...>) {
        const auto add = [&]<std::size_t At>() {
            if constexpr (At == I) {
                children.push_back(own_source(part));
            } else {
                children.push_back(own_source(field_port<At>(whole)));
            }
        };
        (add.template operator()<J>(), ...);
    }(std::make_index_sequence<detail::field_count<S>>{});
    const auto* schema = hgraph::schema_descriptor<S>::ts_meta();
    if constexpr (detail::holds_abstract<S>) {
        return hgraph::Port<S>{whole.wiring(),
                               detail::with_struct_of(
                                   whole.given(), detail::structural_given(schema, std::move(children)), schema)};
    } else {
        return hgraph::Port<S>{whole.wiring(), hgraph::WiringPortRef::structural_source(schema, std::move(children))};
    }
}

namespace detail {
/// `only_departures` of a struct or a tuple, asked of each field in order. hgraph
/// calls a list whose last window lost its value unmodified, so `Departures` passes
/// it as quiet. Where nothing but departures is found, each field is asked for such
/// a loss, as `bundle_names_change` asks it (TIME-7, END-5, TYPE-16).
template <class E>
bool bundle_only_departures(const E& view) {
    return [&]<std::size_t... I>(std::index_sequence<I...>) {
        Departures parts;
        return (parts.take(child<I>(view)) && ...) && parts.some() && !(lost(view, child<I>(view), I) || ...);
    }(std::make_index_sequence<field_count<schema_of<E>>>{});
}

/// `names_change` of a struct or a tuple: a part keeps the update, or was lost.
template <class E>
bool bundle_names_change(const E& view) {
    const auto changed = [&](const auto& part, std::size_t index) {
        return keeps_update(part) || lost(view, part, index);
    };
    return [&]<std::size_t... I>(std::index_sequence<I...>) {
        return (changed(child<I>(view), I) || ...);
    }(std::make_index_sequence<field_count<schema_of<E>>>{});
}

/// Adds `name`, the field or the position `I`, to what `change` removes.
template <std::size_t I, class D>
void part_removed(D& change) {
    if constexpr (is_tuple_delta<D>::value) {
        change.removed.insert(static_cast<i64>(I));
    } else {
        change.removed_.emplace(field_name<I, D>);
    }
}

/// The delta of a struct or a tuple in a list that the reader was given in this cycle
/// (`mode` is not `kept`, TIME-10): each part that holds a value has an update,
/// quiet or shared with the list left as it may be (CTRL-13.1), and one that the
/// reader held in that list and that has no value here is removed (CTRL-13.2). A
/// reader that held no list lost nothing (CTRL-13.6).
template <class D, class E>
D bundle_delta_taken(const E& view, taking mode) {
    using S = schema_of<E>;
    D change{};
    [&]<std::size_t... I>(std::index_sequence<I...>) {
        (
            [&] {
                const auto part = child<I>(view);
                if (auto update = update_taken<typename field_of<I, S>::schema>(part, mode)) {
                    part_of<I>(change) = std::move(*update);
                } else if (mode == taking::switched && lost(view, part, I)) {
                    part_removed<I>(change);
                }
            }(),
            ...);
    }(std::make_index_sequence<field_count<S>>{});
    return change;
}

/// Whether `change`, made by `bundle_delta_taken` of the form `S`, names a change, or
/// a window in it was sampled (TYPE-16c).
template <class S, class D>
bool bundle_taken_names_change(const D& change) {
    return [&]<std::size_t... I>(std::index_sequence<I...>) {
        return ((is_window<typename field_of<I, S>::schema>::value || part_of<I>(change).has_value() ||
                 removes_part<I>(change)) ||
                ...);
    }(std::make_index_sequence<field_count<S>>{});
}
} // namespace detail

/// The endpoint of a struct, `NativeTSB<T>`: hgraph's nominal bundle whose
/// whole value is the aggregate `T`. One of a plain abstract struct has the
/// fields it declares and no whole value (TIME-9a.3: "there is no value to
/// read, since none is of an abstract struct alone").
template <class T, class... F>
struct endpoint_read<hgraph::NominalTSB<T, F...>> {
    using schema = hgraph::NominalTSB<T, F...>;
    using value_type = schema_value_t<schema>;
    /// TYPE-16: the delta of the struct as it is applied, which the value's
    /// C++ type does not say where an argument is an atomic.
    using delta_type = delta_t<detail::bundle_origin_t<T>>;

    /// END-7: a collection with no valid children has no value. hgraph
    /// may have allocated its bundle for a delta with no fields. A struct
    /// with no field is valid once published.
    template <class E>
    static bool valid(const E& view) {
        if constexpr (sizeof...(F) == 0) {
            return view.valid() && !detail::removal_pending(view);
        } else {
            return view.valid() && [&]<std::size_t... I>(std::index_sequence<I...>) {
                return (fn_valid(child<I>(view)) || ...);
            }(std::index_sequence_for<F...>{});
        }
    }

    /// TIME-9: "`all_valid` is true where every one is, by its own `valid`,
    /// one level deep ... It is true of a valid empty collection.
    /// `all_valid` of a collection that is not valid is false."
    template <class E>
    static bool all_valid(const E& view) {
        return valid(view) && [&]<std::size_t... I>(std::index_sequence<I...>) {
            return ((detail::optional_field<value_type, I, typename F::schema> || fn_valid(child<I>(view))) && ...);
        }(std::index_sequence_for<F...>{});
    }

    /// Whether the struct can be read whole: it is valid, and every field
    /// can be, a struct's whole, an optional one always (null where it is
    /// not valid), and any other's by its `valid`.
    template <class E>
    static bool complete(const E& view) {
        if constexpr (abstract_value<value_type>) {
            return false;
        } else {
            return valid(view) && [&]<std::size_t... I>(std::index_sequence<I...>) {
                return ([&] {
                    const auto part = child<I>(view);
                    if constexpr (detail::optional_field<value_type, I, typename F::schema>) {
                        if (!fn_valid(part)) {
                            return true;
                        }
                    }
                    return detail::readable(part);
                }() && ...);
            }(std::index_sequence_for<F...>{});
        }
    }

    /// The struct, read from its fields, which can each be read whole.
    template <class E>
    static value_type value(const E& view)
        requires abstract_value<value_type>
    {
        static_cast<void>(view);
        throw std::logic_error("hglrt: a plain abstract struct has no whole value");
    }
    template <class E>
    static value_type value(const E& view) {
        value_type whole{};
        [&]<std::size_t... I>(std::index_sequence<I...>) {
            (
                [&] {
                    const auto part = child<I>(view);
                    if constexpr (detail::optional_field<value_type, I, typename F::schema>) {
                        if (!fn_valid(part)) {
                            return;
                        }
                    }
                    whole.*std::get<I>(detail::members_of<value_type>) = detail::value_of(part);
                }(),
                ...);
        }(std::index_sequence_for<F...>{});
        return whole;
    }

    /// TYPE-16: a struct's delta has "a property for each field ... of type
    /// `delta<F>?`: null where the field did not change": each field that
    /// published in the cycle, with its delta. TYPE-16i: "`removed` holds the
    /// name of each field ... that was valid before the cycle and is not
    /// valid after it".
    template <class E>
    static delta_type delta(const E& view) {
        delta_type change{};
        [&]<std::size_t... I>(std::index_sequence<I...>) {
            (
                [&] {
                    const auto part = child<I>(view);
                    // TYPE-11, CTRL-2: a window can tick with no arrival.
                    if (detail::has_update(part)) {
                        change.*std::get<I>(detail::members_of<delta_type>) =
                            endpoint_read<schema_of<decltype(part)>>::delta(part);
                    } else if (detail::lost(view, part, I)) {
                        change.removed_.emplace(detail::field_name<I, delta_type>);
                    }
                }(),
                ...);
        }(std::index_sequence_for<F...>{});
        return change;
    }

    /// The same where the reader was given the list that holds it in this cycle.
    template <class E>
    static delta_type delta(const E& view, detail::taking mode) {
        return mode == detail::taking::kept ? delta(view) : detail::bundle_delta_taken<delta_type>(view, mode);
    }
    static bool taken_names_change(const delta_type& change) {
        return detail::bundle_taken_names_change<schema>(change);
    }

    /// TIME-7: the struct ticks for what left a window in it alone.
    template <class E>
    static bool only_departures(const E& view) {
        return detail::bundle_only_departures(view);
    }

    /// TYPE-16c: whether `delta` has an update or a removal, or a window was sampled.
    template <class E>
    static bool names_change(const E& view) {
        return detail::bundle_names_change(view);
    }

    /// The whole value the struct holds, where it can be read whole, and
    /// none where a part of it is not valid.
    template <class E>
    static std::optional<value_type> held(const E& view) {
        if (!complete(view)) {
            return std::nullopt;
        }
        return value(view);
    }
};

/// The endpoint of a tuple, hgraph's `UnNamedTSB` of a field for each
/// position.
template <class... F>
struct endpoint_read<hgraph::UnNamedTSB<F...>> {
    using schema = hgraph::UnNamedTSB<F...>;
    using value_type = schema_value_t<schema>;
    using delta_type = tuple_delta_t<value_type, typename endpoint_read<typename F::schema>::delta_type...>;

    /// END-7: a tuple with no valid position has no value, and one with no
    /// position is valid once `()` is published (TIME-7).
    template <class E>
    static bool valid(const E& view) {
        if constexpr (sizeof...(F) == 0) {
            return view.valid() && !detail::removal_pending(view);
        } else {
            return view.valid() && [&]<std::size_t... I>(std::index_sequence<I...>) {
                return (fn_valid(child<I>(view)) || ...);
            }(std::index_sequence_for<F...>{});
        }
    }

    /// TIME-9, as a struct's: every position valid by its own `valid`.
    template <class E>
    static bool all_valid(const E& view) {
        return valid(view) && [&]<std::size_t... I>(std::index_sequence<I...>) {
            return (detail::asked_valid(child<I>(view)) && ...);
        }(std::index_sequence_for<F...>{});
    }

    /// Whether the tuple can be read whole: every position can.
    template <class E>
    static bool complete(const E& view) {
        return valid(view) && [&]<std::size_t... I>(std::index_sequence<I...>) {
            return (detail::readable(child<I>(view)) && ...);
        }(std::index_sequence_for<F...>{});
    }

    /// The tuple, read from its positions, which can each be read whole.
    template <class E>
    static value_type value(const E& view) {
        return [&]<std::size_t... I>(std::index_sequence<I...>) {
            return value_type{detail::value_of(child<I>(view))...};
        }(std::index_sequence_for<F...>{});
    }

    /// END-3, TYPE-16c: `updated` holds each position that published in the
    /// cycle, with its delta, and null for each other, and `removed` each
    /// that lost its value in it, as a struct's delta names its fields.
    template <class E>
    static delta_type delta(const E& view) {
        delta_type change;
        if constexpr (sizeof...(F) != 0) {
            [&]<std::size_t... I>(std::index_sequence<I...>) {
                (
                    [&] {
                        const auto part = child<I>(view);
                        // TYPE-11: a window can tick with no arrival.
                        if (detail::has_update(part)) {
                            std::get<I>(change.updated) = endpoint_read<schema_of<decltype(part)>>::delta(part);
                        } else if (detail::lost(view, part, I)) {
                            change.removed.insert(static_cast<i64>(I));
                        }
                    }(),
                    ...);
            }(std::index_sequence_for<F...>{});
        }
        return change;
    }

    /// The same where the reader was given the list that holds it in this cycle.
    template <class E>
    static delta_type delta(const E& view, detail::taking mode) {
        return mode == detail::taking::kept ? delta(view) : detail::bundle_delta_taken<delta_type>(view, mode);
    }
    static bool taken_names_change(const delta_type& change) {
        return detail::bundle_taken_names_change<schema>(change);
    }

    /// TIME-7: the tuple ticks for what left a window in it alone.
    template <class E>
    static bool only_departures(const E& view) {
        return detail::bundle_only_departures(view);
    }

    /// TYPE-16c: whether `delta` has an update or a removal, or a window was sampled.
    template <class E>
    static bool names_change(const E& view) {
        return detail::bundle_names_change(view);
    }

    /// The whole value the tuple holds, or none where a part is not valid.
    template <class E>
    static std::optional<value_type> held(const E& view) {
        if (!complete(view)) {
            return std::nullopt;
        }
        return value(view);
    }
};

namespace detail {

/// A struct's parts are its fields, and a tuple's its positions, each by its
/// place in the type.
template <class S>
    requires bundle<S>
struct parts<S> {
    static constexpr bool by_position = true;

    template <class E, class F>
    static void at(const E& view, i64 index, std::source_location, F act) {
        [&]<std::size_t... I>(std::index_sequence<I...>) {
            (
                [&] {
                    if (index == static_cast<i64>(I)) {
                        act(index, Child<decltype(child<I>(view))>{child<I>(view)});
                    }
                }(),
                ...);
        }(std::make_index_sequence<field_count<S>>{});
    }

    template <class F>
    static void vacant(i64 index, std::source_location, F act) {
        [&]<std::size_t... I>(std::index_sequence<I...>) {
            (
                [&] {
                    if (index == static_cast<i64>(I)) {
                        act(index, std::type_identity<typename field_of<I, S>::schema>{});
                    }
                }(),
                ...);
        }(std::make_index_sequence<field_count<S>>{});
    }

    /// END-7: with no valid part left it has lost its value, which hgraph tells
    /// what holds it of the whole alone (END-4). That would clear the size that
    /// a list in it keeps (TYPE-16), so one with such a list is left as where
    /// the list lost its last value (#2026). What an evaluation holds is settled
    /// when it ends (part_writes.h).
    template <class E>
    static void emptied(const E& view) {
        if constexpr (!staged_place<E>) {
            if (!keeps_size(view.base())) {
                fn_invalidate(view);
            }
        }
    }
};

} // namespace detail

namespace detail {

/// Publishes `part`, the `I`-th field of a whole struct `T`, to `out`. Where the
/// field may be left out (`may_be_left_out`) and `part` is null, the struct holds
/// none, and `out` keeps no value (TYPE-5, TIME-7).
template <class T, std::size_t I, class O, class M>
void publish_field(const O& out, const M& part, std::source_location where) {
    if constexpr (may_be_left_out<T, I>()) {
        if (!part.has_value()) {
            if (fn_valid(out)) {
                invalidated(out);
            }
        } else if constexpr (whole_optional_schema<schema_of<O>>::value) {
            hglrt::publish(out, part, where);
        } else {
            hglrt::publish(out, *part, where);
        }
    } else {
        hglrt::publish(out, part, where);
    }
}

/// `return value` and `out = value` of a struct or a tuple (TIME-7): "take
/// a complete value of the result's type T, published whole, or a
/// `delta<T>` (TYPE-16), published as that change". A whole value publishes
/// every field, the same value again included; a delta publishes each field
/// it holds, and leaves each field that is null as it was ("In a tuple's
/// position or a struct's field, null leaves the position or the field as
/// it was"). Each field publishes as its own form does. The delta then
/// invalidates each valid field or position that it names in `removed`
/// (TYPE-16i), after what it sets: one that keeps a part valid stays valid
/// throughout. One that is not valid is left as it is, the size of a growing
/// list that lost every value included (TYPE-16h).
template <class E, class V>
void publish_bundle(const E& out, const V& value, std::source_location where = std::source_location::current()) {
    using S = schema_of<E>;
    using Read = endpoint_read<S>;
    using Whole = typename Read::value_type;
    constexpr std::size_t count = detail::field_count<S>;
    if constexpr (count == 0) {
        // TIME-7: a struct or a tuple with no child is published as an empty
        // collection is: its one value, or the delta that names no change,
        // makes one that is not valid valid, and ticks. Given to a valid one
        // it is no tick.
        static_assert(std::is_same_v<V, Whole> || std::is_same_v<V, typename Read::delta_type>,
                      "hglrt::publish: a whole value of the result's type, or its delta");
        if constexpr (!std::is_same_v<V, Whole>) {
            detail::check_removed(value, where);
        }
        detail::give_empty(out);
    } else if constexpr (std::is_same_v<V, Whole>) {
        [&]<std::size_t... I>(std::index_sequence<I...>) {
            if constexpr (detail::is_tuple<Whole>::value) {
                (hglrt::publish(child<I>(out), std::get<I>(value), where), ...);
            } else if constexpr (abstract_value<Whole>) {
                // TIME-9a.3: "A `Round(...)` that a node gives as a `Shape`
                // publishes its `name`."
                (hglrt::publish(child<I>(out), std::invoke(std::get<I>(abstract_fields<Whole>::members), value),
                                where),
                 ...);
            } else {
                (publish_field<Whole, I>(child<I>(out), value.*std::get<I>(detail::members_of<Whole>), where), ...);
            }
        }(std::make_index_sequence<count>{});
    } else {
        static_assert(std::is_same_v<V, typename Read::delta_type>,
                      "hglrt::publish: a whole value of the result's type, or its delta");
        detail::check_removed(value, where);
        const bool held = fn_valid(out);
        [&]<std::size_t... I>(std::index_sequence<I...>) {
            (
                [&] {
                    if (const auto& part = detail::part_of<I>(value); part.has_value()) {
                        hglrt::publish(child<I>(out), *part, where);
                    }
                }(),
                ...);
            (
                [&] {
                    if (!detail::removes_part<I>(value)) {
                        return;
                    }
                    if (const auto part = child<I>(out); fn_valid(part)) {
                        detail::invalidated(part);
                    }
                }(),
                ...);
        }(std::make_index_sequence<count>{});
        if (held && !fn_valid(out)) {
            detail::parts<S>::emptied(out);
        }
    }
}

} // namespace detail

/// `out.tags = value` of a field `V?` whose `?` says only that it may be left out
/// (TYPE-5, TYPE-14). Its child has the form of V, so `give` gets what a `value`
/// that is not null holds, or the delta that `value` is, and a null, which is no
/// value of the child, runs `withdraw` instead (TIME-7).
template <class V, class Give, class Withdraw>
void give_or_withdraw(const V& value, Give&& give, Withdraw&& withdraw) {
    if constexpr (std::is_same_v<V, std::nullopt_t>) {
        withdraw();
    } else if constexpr (detail::is_optional<V>::value || detail::is_recursive<V>::value) {
        if (value.has_value()) {
            give(*value);
        } else {
            withdraw();
        }
    } else {
        give(value);
    }
}

/// The part of `root` at `path`, a field left out by a null, loses its value as
/// one that `invalidate` names does. `root` is `out` or an entry of a dictionary
/// in it, which an evaluation that holds its writes reaches by `within`.
template <class O>
void withdraw_part(const O& root, std::initializer_list<i64> path,
                   std::source_location where = std::source_location::current()) {
    if constexpr (requires { root.within([](const auto&) {}); }) {
        root.within([&](const auto& part) { invalidate_part(part, path, where); }, where);
    } else {
        invalidate_part(root, path, where);
    }
}

/// TIME-7: an input passed on. Gives `write` the delta that `endpoint` received in
/// this cycle, and does nothing where it received none. No value is read. For an
/// abstract struct this is the delta of its declared fields (TIME-9a.3). `mode` is
/// the reader's standing to the list that the endpoint is, or is a position of.
template <class E, class F>
void passed_on(const E& endpoint, detail::taking mode, F&& write) {
    using S = schema_of<E>;
    // TIME-10: a new designation is sampled even if its producer is quiet.
    const bool changed = mode == detail::taking::kept ? detail::has_update(endpoint)
                                                      : detail::has_delta_taking<S>(endpoint, mode);
    if (changed) {
        const auto& delta = detail::delta_taken<S>(endpoint, mode);
        write(delta);
    }
}

/// The same to `out`, the node's result or what an evaluation holds of it, whose
/// type is that of `endpoint` or the nullable of it.
template <class O, class E>
void pass_on(O&& out, const E& endpoint, std::source_location where = std::source_location::current(),
             const Invalidation* invalidated = nullptr, detail::taking mode = detail::taking::kept) {
    passed_on(endpoint, mode, [&](const auto& delta) {
        // TIME-7, END-4, END-11: only the parts supplied by this delta are writes.
        if (invalidated) {
            invalidated->admit(out, delta, where);
        }
        hglrt::publish(out, delta, where);
    });
}

/// A struct or a tuple read whole as a part of another form, a list's
/// element or a dictionary's entry (TIME-1: "So does one of a child that is
/// a struct, a tuple or a fixed list ... requires `all_valid`"): its value
/// where it can be read whole, and none otherwise.
template <class S>
    requires detail::bundle<S>
struct whole<S> {
    static constexpr const char* read_error(const auto&) {
        return "a struct or a tuple read whole is not all valid";
    }

    template <class E>
    static std::optional<schema_value_t<S>> read(const E& view) {
        return endpoint_read<S>::held(view);
    }
};

/// A struct or a tuple published whole or as a change (TIME-7). Its delta is
/// the endpoint's. A window position takes an arrival (TYPE-11).
template <class S>
    requires detail::bundle<S>
struct publisher<S> {
    template <class O>
    static void whole(const O& out, const schema_value_t<S>& value, std::source_location where) {
        detail::publish_bundle(out, value, where);
    }
    template <class O>
    static void change(const O& out, const typename endpoint_read<S>::delta_type& delta,
                       std::source_location where) {
        detail::publish_bundle(out, delta, where);
    }
};

/// The delta of a struct or a tuple gives one that is not valid a value where
/// it gives a field or a position one, or where the type has none (TIME-7):
/// `delta<Quote>()` sets no child, and changes no validity.
template <class S>
    requires detail::bundle<S>
struct gives_value<S> {
    template <class E, class V>
    static bool of(const E& endpoint, const V& value) {
        constexpr std::size_t count = detail::field_count<S>;
        if constexpr (count != 0 && std::is_same_v<V, typename endpoint_read<S>::delta_type>) {
            return [&]<std::size_t... I>(std::index_sequence<I...>) {
                const auto given = [&]<std::size_t At>(const auto& part, std::integral_constant<std::size_t, At>) {
                    using Part = gives_value<typename detail::field_of<At, S>::schema>;
                    if (!part.has_value()) {
                        return false;
                    }
                    if constexpr (std::is_same_v<E, not_held>) {
                        return Part::of(endpoint, *part);
                    } else {
                        return Part::of(child<At>(endpoint), *part);
                    }
                };
                return (given(detail::part_of<I>(value), std::integral_constant<std::size_t, I>{}) || ...);
            }(std::make_index_sequence<count>{});
        } else {
            return true;
        }
    }

    /// Whether `value` gives the part of it at `place` a value
    /// (`detail::supplies`): a delta the update of its field or position, and a
    /// whole value every one.
    template <class E, class V>
    static bool part(const E& endpoint, const V& value, std::span<const i64> place) {
        constexpr std::size_t count = detail::field_count<S>;
        const auto given = [&]<std::size_t At>(const auto& part, std::integral_constant<std::size_t, At>) {
            using Part = typename detail::field_of<At, S>::schema;
            if constexpr (std::is_same_v<E, not_held>) {
                return detail::supplies<Part>(endpoint, part, place.subspan(1));
            } else {
                return detail::supplies<Part>(child<At>(endpoint), part, place.subspan(1));
            }
        };
        return [&]<std::size_t... I>(std::index_sequence<I...>) {
            return ([&] {
                if (place.front() != static_cast<i64>(I)) {
                    return false;
                }
                constexpr std::integral_constant<std::size_t, I> at{};
                if constexpr (std::is_same_v<V, typename endpoint_read<S>::delta_type>) {
                    const auto& part = detail::part_of<I>(value);
                    return part.has_value() && given(*part, at);
                } else if constexpr (detail::is_tuple<V>::value) {
                    return given(std::get<I>(value), at);
                } else {
                    const auto& part = value.*std::get<I>(detail::members_of<V>);
                    if constexpr (detail::may_be_left_out<V, I>()) {
                        return part.has_value() && given(part, at);
                    } else {
                        return given(part, at);
                    }
                }
            }() || ...);
        }(std::make_index_sequence<count>{});
    }
};

// ---- A nullable struct or tuple, `Quote?`, `tuple<i64, i64>?` (TYPE-9, TYPE-14)
//
// The form is V's own with a null mark beside it (`null_or`, endpoints.h). The
// mark is set by a published null, which first invalidates each valid child of V
// (TIME-9), and goes once V has a value again, and only then: `delta<Quote>()`
// after a null changes no validity, and the null stays (TIME-7). A delta after a
// null, or where nothing was published, makes only the parts it names valid.

namespace detail {
/// Whether `T` is a struct the compiler writes, whose fields `fields` names.
template <class T>
concept native_struct = requires { hgraph::native_bundle<T>::members; };

/// Whether `T` is a struct the compiler writes, an abstract one among them, or a
/// tuple, whose delta names its parts (TYPE-16).
template <class T>
concept value_with_parts = native_struct<T> || abstract_value<T> || is_tuple<T>::value;

/// The `I`-th part of `value`, a struct's field or a tuple's position.
template <std::size_t I, class T>
auto& held_part(T& value) {
    using Value = std::remove_cv_t<T>;
    if constexpr (is_tuple<Value>::value) {
        return std::get<I>(value);
    } else {
        return value.*std::get<I>(members_of<Value>);
    }
}

/// The type of the `I`-th part of a `T`. An abstract struct gives its fields
/// through functions, and lists their types.
template <std::size_t I, class T>
struct part_type {
    using type = std::remove_cvref_t<decltype(held_part<I>(std::declval<T&>()))>;
};
template <std::size_t I, abstract_value T>
struct part_type<I, T> {
    using type = std::tuple_element_t<I, typename abstract_fields<T>::types>;
};

/// How many fields or positions the struct or tuple `T` has.
template <class T>
inline constexpr std::size_t part_count = [] {
    if constexpr (is_tuple<T>::value) {
        return std::tuple_size_v<T>;
    } else if constexpr (abstract_value<T>) {
        return std::tuple_size_v<typename abstract_fields<T>::types>;
    } else {
        return std::tuple_size_v<std::remove_cvref_t<decltype(members_of<T>)>>;
    }
}();

/// Walks a delta `property` of a value of `F` through nullable, struct, tuple
/// and list shapes, asking `Check` for the base answer at each shape.
template <class Check, class F, class P>
bool match_part_within([[maybe_unused]] const P& property) {
    if constexpr (is_optional<F>::value && is_nullable_delta<P>::value) {
        return property.value.has_value() ? match_part_within<Check, typename F::value_type>(*property.value)
                                          : Check::on_null;
    } else if constexpr (value_with_parts<F> && !std::is_same_v<F, P> &&
                         (struct_change<P> || is_tuple_delta<P>::value)) {
        if (Check::template on_bundle<F>(property)) {
            return true;
        }
        if constexpr (part_count<F> == 0) {
            return false;
        } else {
            return [&]<std::size_t... I>(std::index_sequence<I...>) {
                return ([&] {
                    using Part = typename part_type<I, F>::type;
                    const auto& given = part_of<I>(property);
                    return given.has_value() && match_part_within<Check, Part>(*given);
                }() || ...);
            }(std::make_index_sequence<part_count<F>>{});
        }
    } else if constexpr ((is_fixed_list<F>::value || (Check::walks_growing_list && is_list<F>::value)) &&
                         is_list_delta<P>::value) {
        return Check::template on_list<F>(property) || std::ranges::any_of(property.updated, [](const auto& entry) {
            return match_part_within<Check, typename F::value_type>(entry.second);
        });
    } else {
        return Check::on_leaf;
    }
}

struct RemovesPartCheck {
    static constexpr bool on_null = false;
    static constexpr bool on_leaf = false;
    static constexpr bool walks_growing_list = true;

    template <class F, class P>
    static bool on_bundle(const P& property) {
        return removes_any(property);
    }
    template <class F, class P>
    static bool on_list(const P& property) {
        return !property.removed.empty();
    }
};

struct SetsPartCheck {
    static constexpr bool on_null = true;
    static constexpr bool on_leaf = true;
    static constexpr bool walks_growing_list = false;

    template <class F, class P>
    static bool on_bundle(const P&) {
        return part_count<F> == 0;
    }
    template <class F, class P>
    static bool on_list(const P&) {
        return std::tuple_size_v<F> == 0;
    }
};

/// Whether `property`, a delta of a value of `F`, removes a part of it at any
/// depth (TYPE-16, TYPE-16i).
template <class F, class P>
bool removes_part_within(const P& property) {
    return match_part_within<RemovesPartCheck, F>(property);
}

/// Whether `property`, a delta of a value of `F`, sets a part of it, at any
/// depth (TIME-7: `delta<Quote>()` "sets no child"). A struct or a fixed list
/// with no part is set by its delta, as a growing collection is.
template <class F, class P>
bool sets_part(const P& property) {
    return match_part_within<SetsPartCheck, F>(property);
}
} // namespace detail

/// The endpoint of the V in `view`, the endpoint of a `V?` with parts: its
/// children are the `V?`'s own (TIME-9). It has no value while a null is held.
template <class E>
auto held_view(const E& view) {
    static_assert(detail::null_or_schema<schema_of<E>>::value, "hglrt::held_view: a nullable with parts");
    return child<1>(view);
}

/// The connection of the V in `port`, a connection of a `V?` with parts. It is
/// a selection, as `field_port` is: no node is made and nothing is read.
template <class S>
hgraph::Port<typename detail::null_or_schema<S>::held> held_port(const hgraph::Port<S>& port) {
    return field_port<1>(port);
}

/// The endpoint of a `V?` with parts, `null_or<S>`.
template <class S>
struct endpoint_read<null_or<S>> {
    using payload_type = schema_value_t<S>;
    using value_type = std::optional<payload_type>;
    using delta_type = nullable_delta<payload_type, typename endpoint_read<S>::delta_type>;

    /// Whether it holds a published null. It asks the mark alone.
    template <class E>
    static bool is_null(const E& view) {
        return child<0>(view).valid();
    }

    /// TYPE-15, TIME-9: a null is a value, and otherwise V says.
    template <class E>
    static bool valid(const E& view) {
        return is_null(view) || fn_valid(held_view(view));
    }

    /// TIME-9: a published null is all valid, with no child valid.
    template <class E>
        requires requires(const E& view) { fn_all_valid(held_view(view)); }
    static bool all_valid(const E& view) {
        return is_null(view) || fn_all_valid(held_view(view));
    }

    /// END-3, TYPE-16: the null published, or what V's own children published.
    template <class E>
    static delta_type delta(const E& view) {
        if (is_null(view)) {
            return delta_type{};
        }
        return delta_type{endpoint_read<S>::delta(held_view(view))};
    }

    /// The same where the reader was given the list that holds it in this cycle.
    template <class E>
    static delta_type delta(const E& view, detail::taking mode) {
        if (is_null(view)) {
            return delta_type{};
        }
        return delta_type{detail::delta_taken<S>(held_view(view), mode)};
    }
    static bool taken_names_change(const delta_type& change) {
        if constexpr (requires { endpoint_read<S>::taken_names_change(*change.value); }) {
            return !change.value.has_value() || endpoint_read<S>::taken_names_change(*change.value);
        } else {
            return true;
        }
    }

    /// TIME-7: it ticks for what left a window in V alone.
    template <class E>
        requires requires(const E& view) { endpoint_read<S>::only_departures(held_view(view)); }
    static bool only_departures(const E& view) {
        return !is_null(view) && !detail::cleared_in_cycle(child<0>(view)) &&
               endpoint_read<S>::only_departures(held_view(view));
    }
};

/// TIME-1: a null, or V where it can be read whole.
template <class S>
struct whole<null_or<S>> {
    template <class E>
    static const char* read_error(const E& view) {
        if constexpr (requires { whole<S>::read_error(held_view(view)); }) {
            if (fn_valid(view)) {
                return whole<S>::read_error(held_view(view));
            }
        }
        return "the nullable read is not valid";
    }

    template <class E>
    static std::optional<schema_value_t<null_or<S>>> read(const E& view) {
        using Value = schema_value_t<null_or<S>>;
        if (endpoint_read<null_or<S>>::is_null(view)) {
            return std::optional<Value>{std::in_place, std::nullopt};
        }
        auto held = detail::read_whole(held_view(view));
        if (!held.has_value()) {
            return std::nullopt;
        }
        return std::optional<Value>{std::in_place, *std::move(held)};
    }
};

/// Takes the null mark off `out`, the output of a `V?` with parts, where V has a
/// value. Each write to a part of V, or to V, is followed by this.
template <class O>
void settle_null(const O& out) {
    if constexpr (requires { out.within([](const auto&) {}); }) {
        // A place below an entry reaches what is held through the evaluation.
        out.within([](const auto& part) { settle_null(part); });
    } else if (const auto mark = child<0>(out); mark.valid() && fn_valid(held_view(out))) {
        fn_invalidate(mark);
    }
}

template <class S>
struct publisher<null_or<S>> {
    template <class O>
    static void whole(const O& out, const schema_value_t<null_or<S>>& value, std::source_location where) {
        const auto held = held_view(out);
        if (value.has_value()) {
            detail::publisher_of<std::remove_cvref_t<decltype(held)>, S>::type::whole(held, *value, where);
            settle_null(out);
        } else {
            // TIME-3, TIME-9: each valid child loses its value, which wakes what
            // reads it, once. A second null has none to clear.
            detail::cleared_child(held);
            child<0>(out).set(true);
        }
    }

    template <class O>
    static void change(const O& out, const typename endpoint_read<null_or<S>>::delta_type& delta,
                       std::source_location where) {
        if (!delta.value.has_value()) {
            whole(out, std::nullopt, where);
            return;
        }
        const bool had = fn_valid(out);
        const auto held = held_view(out);
        detail::publisher_of<std::remove_cvref_t<decltype(held)>, S>::type::change(held, *delta.value, where);
        settle_null(out);
        if constexpr (detail::has_parts<S>) {
            if (had && !fn_valid(out)) {
                detail::parts<null_or<S>>::emptied(out);
            }
        }
    }
};

/// A null is a value (TYPE-16g), and what V's delta gives is V's to say (TIME-7).
template <class S>
struct gives_value<null_or<S>> {
    template <class E, class V>
    static bool of(const E& endpoint, const V& value) {
        return payload(endpoint, value, true,
                       [](const auto& held, const auto& given) { return gives_value<S>::of(held, given); });
    }

    /// The parts are V's: a null gives none of them a value.
    template <class E, class V>
    static bool part(const E& endpoint, const V& value, std::span<const i64> place) {
        return payload(endpoint, value, false, [&](const auto& held, const auto& given) {
            return detail::supplies<S>(held, given, place);
        });
    }

  private:
    /// `ask` of V's endpoint and what `value` publishes to it, or `null` where
    /// that is a null.
    template <class E, class V, class F>
    static bool payload(const E& endpoint, const V& value, bool null, const F& ask) {
        if constexpr (std::is_same_v<V, std::nullopt_t>) {
            return null;
        } else if constexpr (std::is_same_v<V, schema_value_t<null_or<S>>>) {
            return value.has_value() ? payload(endpoint, *value, null, ask) : null;
        } else if constexpr (std::is_same_v<V, typename endpoint_read<null_or<S>>::delta_type>) {
            return value.value.has_value() ? payload(endpoint, *value.value, null, ask) : null;
        } else if constexpr (std::is_same_v<E, not_held>) {
            return ask(endpoint, value);
        } else {
            return ask(held_view(endpoint), value);
        }
    }
};

/// `quote == null` of the endpoint `view` of a `V?` with parts, in a hook
/// (ERR-12): whether it holds a null, whatever parts of V are valid. As a read of
/// it does, it needs `view` valid (TIME-1), or one its parent's `all_valid`
/// admits, which is null where it is not valid (TIME-9, `read_as`).
template <read_as As = read_as::value, class E>
bool fn_is_null(const E& view, std::source_location where = std::source_location::current()) {
    if (!fn_valid(view)) {
        if constexpr (As == read_as::admitted_value) {
            if (detail::present(view) && !detail::entry(view)) {
                return true;
            }
        }
        unset_read("a nullable that is not valid is compared with null", where);
    }
    return endpoint_read<schema_of<E>>::is_null(view);
}

/// The endpoint of V where a value of it is read through `view`, a `V?` with
/// parts, `quote.bid` in a hook (TIME-9, ERR-12): a held null raises
/// `value.null`. The part itself says whether it is valid.
template <class E>
auto non_null_view(const E& view, std::source_location where = std::source_location::current()) {
    if (endpoint_read<schema_of<E>>::is_null(view)) {
        fail(codes::null_read, "a null value was read", where);
    }
    return held_view(view);
}

/// The same where the read returns its failure (ERR-5).
template <class E>
auto propagate_non_null_view(const E& view) {
    if (endpoint_read<schema_of<E>>::is_null(view)) {
        throw return_error<error>{make_error("a null value was read", std::string{codes::null_read})};
    }
    return held_view(view);
}

/// The endpoint of V on the way to a child that a binding holds (END-8, ERR-14):
/// where the use `reads` a value a null fails it, and is no matter to another.
/// `Returns` is true where the failure is returned.
template <bool Returns, class E>
auto used_view(const E& view, bool reads, std::source_location where) {
    if (!reads) {
        return held_view(view);
    }
    if constexpr (Returns) {
        return propagate_non_null_view(view);
    } else {
        return non_null_view(view, where);
    }
}

namespace detail {

/// The parts of a `V?` are V's, by the same places.
template <class S>
    requires has_parts<S>
struct parts<null_or<S>> {
    static constexpr bool by_position = true;

    template <class E, class F>
    static void at(const E& view, i64 index, std::source_location where, F act) {
        parts<S>::at(held_view(view), index, where, std::move(act));
    }

    template <class F>
    static void vacant(i64 index, std::source_location where, F act) {
        parts<S>::vacant(index, where, std::move(act));
    }

    /// END-7: as a struct's or a tuple's.
    template <class E>
    static void emptied(const E& view) {
        if constexpr (!staged_place<E>) {
            if (!keeps_size(view.base())) {
                fn_invalidate(view);
            }
        }
    }
};

template <class E>
bool readable(const E& view) {
    using S = schema_of<E>;
    if constexpr (bundle<S>) {
        return endpoint_read<S>::complete(view);
    } else if constexpr (null_or_schema<S>::value) {
        // TIME-9: one with no value reads as null, and a partly valid one has none.
        return !fn_valid(view) || endpoint_read<S>::is_null(view) || readable(held_view(view));
    } else if constexpr (nullable_schema<S>::value) {
        return true;
    } else if constexpr (requires { view.staged_whole(); }) {
        // TIME-7: the writes that the evaluation holds say what it is.
        return read_whole(view).has_value();
    } else {
        return whole<S>::can_read(view);
    }
}

template <class E>
auto value_of(const E& view) {
    using S = schema_of<E>;
    if constexpr (bundle<S>) {
        return endpoint_read<S>::value(view);
    } else if constexpr (nullable_schema<S>::value) {
        // TIME-1: "In the value it reads, an optional child (TIME-9) that is
        // not valid is null".
        using Value = schema_value_t<S>;
        return fn_valid(view) ? Value{*read_whole(view)} : Value{};
    } else {
        // A scalar's, an enum's and a list's whole value, as its form reads
        // it (`whole`), which `readable` has said it can.
        return *read_whole(view);
    }
}

} // namespace detail

/// The node of a field of an atomic struct's connection: at each
/// publication of the whole struct it publishes the field, as its form
/// publishes a whole value (TYPE-9: "`atomic<V>` stops expansion at a
/// complete ordinary V", so the struct has no child, and the field follows
/// "each whole-struct publication", the same value again included).
template <class Stored, std::size_t I, class Field>
struct AtomicField {
    using S = schema_value_t<hgraph::TS<Stored>>;
    static constexpr auto name = "hgl.atomic_field";

    static void eval(hgraph::In<"whole", hgraph::TS<Stored>> whole, hgraph::Out<Field> out) {
        const S value = checked_whole(whole);
        if constexpr (detail::is_tuple<S>::value) {
            hglrt::publish(out, std::get<I>(value), std::source_location::current());
        } else if constexpr (abstract_value<S>) {
            hglrt::publish(out, std::invoke(std::get<I>(abstract_fields<S>::members), value),
                                 std::source_location::current());
        } else {
            detail::publish_field<S, I>(out, value.*std::get<I>(detail::members_of<S>),
                                        std::source_location::current());
        }
    }
};

/// The connection of the `I`-th field of `whole`, a connection of an
/// atomic struct or an atomic tuple (EXPR-7), whose form is `Field`.
template <std::size_t I, class Field, class S>
hgraph::Port<Field> atomic_field(hgraph::Wiring& wiring, const hgraph::Port<hgraph::TS<S>>& whole) {
    return ::hglrt::shared_node<AtomicField<S, I, Field>>(wiring, whole);
}

/// The node of an element of an atomic list in a graph, `items[1]`: at each
/// publication of the whole list `L` it publishes the element at `index`, the
/// same value again included, as `AtomicField` does a field. An index below
/// zero counts from the end, and one outside the list the cycle gave fails
/// with `value.index_out_of_range` (EXPR-3, EXPR-7).
template <class L, class Element>
struct AtomicElement {
    static constexpr auto name = "hgl.atomic_element";

    static void eval(hgraph::In<"whole", hgraph::TS<L>> whole, hgraph::Scalar<"index", hgraph::Int> index,
                     hgraph::Scalar<"site", Caller> site, hgraph::Out<Element> out) {
        const L value = checked_whole(whole);
        // ERR-17.3: a growing list's bounds are known only when it ticks.
        const auto where = site.value().where;
        hglrt::publish(out, item(value, index.value(), where), where);
    }
};

/// The connection of the element at `index` of `whole`, a connection of an
/// atomic list (EXPR-7), whose form is `Element`. An index outside a fixed
/// list fails as the graph is built (EXPR-3).
template <class Element, class L>
hgraph::Port<Element> atomic_element(hgraph::Wiring& wiring, const hgraph::Port<hgraph::TS<L>>& whole, i64 index,
                                     std::source_location where = std::source_location::current()) {
    if constexpr (detail::is_fixed_list<L>::value) {
        static_cast<void>(detail::list_position(index, std::tuple_size_v<L>, where));
    }
    return ::hglrt::shared_node<AtomicElement<L, Element>>(wiring, whole, index, Caller{where});
}

namespace detail {

/// Publishes the part of `value` that the positions of the sequence name,
/// the outermost first, and `value` itself where there are none: a field of a
/// struct, one an abstract struct declares among them, or a position of a tuple.
template <class O, class T>
void publish_part(const O& out, const T& value, std::source_location where, std::index_sequence<>) {
    hglrt::publish(out, value, where);
}
template <class O, class T, std::size_t I, std::size_t... Rest>
void publish_part(const O& out, const T& value, std::source_location where, std::index_sequence<I, Rest...>) {
    constexpr std::index_sequence<Rest...> rest{};
    if constexpr (is_tuple<T>::value) {
        detail::publish_part(out, std::get<I>(value), where, rest);
    } else if constexpr (abstract_value<T>) {
        detail::publish_part(out, std::invoke(std::get<I>(abstract_fields<T>::members), value), where, rest);
    } else {
        detail::publish_part(out, value.*std::get<I>(members_of<T>), where, rest);
    }
}

} // namespace detail

/// The node of an entry of an atomic dictionary in a graph, `book[key]`, or of
/// a part of one, `legs[key].qty`, whose positions are `Path`: the strict read
/// of the whole dictionary `D` at each publication of it or of the key, the
/// same value again included (GEN-21, conditions 2 and 7). A key the
/// dictionary has not fails with `value.missing_key` (ERR-6, GEN-21b). A key
/// that is a struct or a tuple makes no read until it can be read whole (FN-11).
template <class D, class Key, class Part, class Path>
struct AtomicEntry {
    static constexpr auto name = "hgl.atomic_entry";

    static void eval(hgraph::In<"whole", hgraph::TS<D>> whole, hgraph::In<"key", Key> key,
                     hgraph::Scalar<"site", Caller> site, hgraph::Out<Part> out) {
        const auto wanted = ::hglrt::whole<Key>::read(key);
        if (!wanted.has_value()) {
            return;
        }
        const D value = checked_whole(whole);
        const auto where = site.value().where;
        detail::publish_part(out, entry_at(value, *wanted, where), where, Path{});
    }
};

/// The connection of the entry that `key` names in `whole`, a connection of an
/// atomic dictionary, or of the part of it at `Path`, a `std::index_sequence`
/// (EXPR-7, TYPE-9). `Part` is the form of what is read.
template <class Part, class Path, class D, class Key>
hgraph::Port<Part> atomic_entry(hgraph::Wiring& wiring, const hgraph::Port<hgraph::TS<D>>& whole,
                                const hgraph::Port<Key>& key,
                                std::source_location where = std::source_location::current()) {
    return ::hglrt::shared_node<AtomicEntry<D, Key, Part, Path>>(wiring, whole, key, Caller{where});
}

/// TYPE-3, TYPE-9: converts each whole publication of `atomic<Child>` (and
/// invalidation, END-4) to `atomic<Parent>` where `Child` inherits from the
/// abstract struct `Parent`. TYPE-14: of two optional payloads, a present
/// value converts and a null stays one.
template <class Child, class Parent>
struct AtomicParent {
    static constexpr auto name = "hgl.atomic_parent";

    static void eval(hgraph::In<"value", hgraph::TS<Child>, hgraph::InputValidity::Unchecked> input,
                     hgraph::Out<hgraph::TS<Parent>> out) {
        if (fn_valid(input)) {
            if constexpr (detail::is_optional<Child>::value || detail::is_recursive<Child>::value) {
                // An optional has no nominal bundle that hgraph could copy to its parent's.
                using Payload = std::remove_cvref_t<decltype(*std::declval<const Parent&>())>;
                const Child value = checked_whole(input);
                hglrt::publish(out, value.has_value() ? Parent{Payload(*value)} : Parent{},
                               std::source_location::current());
            } else {
                // The standard library registers `convert` and is absent from the compiler SDK.
                static_cast<void>(out.begin_mutation(out.evaluation_time()).copy_value_from(input.base().value()));
            }
        } else if (fn_valid(out)) {
            fn_invalidate(out);
        }
    }
};

/// TYPE-3, TYPE-9: a connection of `atomic<Child>` converted to one of
/// `atomic<Parent>`, and of `atomic<Child?>` to one of `atomic<Parent?>`.
template <class ParentSchema, class Child>
hgraph::Port<ParentSchema> atomic_parent(hgraph::Wiring& wiring,
                                         const hgraph::Port<hgraph::TS<Child>>& child) {
    using Parent = schema_value_t<ParentSchema>;
    if constexpr (std::is_same_v<Child, Parent>) {
        return child;
    } else {
        if constexpr (detail::is_optional<Child>::value || detail::is_recursive<Child>::value) {
            detail::register_leaf<std::remove_cvref_t<decltype(*std::declval<const Child&>())>>();
        } else {
            detail::register_leaf<Child>();
        }
        return hgraph::wire<AtomicParent<Child, Parent>>(wiring, child);
    }
}

/// The node of `whole_parts`: publishes each whole value it is given through
/// the form `Form`, part by part (TYPE-9, TIME-7).
template <class T, class Form>
struct WholeParts {
    static constexpr auto name = "hgl.whole_parts";

    static void eval(hgraph::In<"whole", hgraph::TS<T>> whole, hgraph::Out<Form> out) {
        publisher<Form>::whole(out, checked_whole(whole), std::source_location::current());
    }
};

/// The connection of the form `Form`, a struct's, a tuple's or a list's, of
/// what `whole` holds whole: a key that has parts, which hgraph gives a mapped
/// child on one endpoint (MAP-9).
template <class Form, class T>
hgraph::Port<Form> whole_parts(hgraph::Wiring& wiring, const hgraph::Port<hgraph::TS<T>>& whole) {
    return hgraph::wire<WholeParts<T, Form>>(wiring, whole);
}

} // namespace hglrt

namespace hglrt {

/// What a trace of an atomic struct `S`, `atomic<S>`, is a trace of (TST-5,
/// TST-16): its value is the whole struct, and so is its delta (TYPE-16:
/// "`atomic<V>`: V: an atomic publishes whole"), which the struct's own
/// delta, field by field, is not. A trace's cell of it is `S`, what core's
/// `record` of `atomic<S>` keeps and its `replay` is given.
template <class S>
struct atomic_trace {
    S value;

    friend bool operator==(const atomic_trace&, const atomic_trace&) = default;
    /// TST-4: as `==`, with each number `within` a tolerance.
    bool close_(const atomic_trace& other, detail::Tolerance& within) const {
        return detail::close_to(value, other.value, within);
    }
};

template <class S>
struct delta_of<atomic_trace<S>> {
    using type = S;
};

/// An `atomic<W?>`'s delta is an optional of the whole W (TYPE-16).
template <detail::whole_optional N>
struct delta_of<atomic_trace<N>> {
    using type = nullable_delta<typename N::value_type, typename N::value_type>;
};

} // namespace hglrt

namespace hglrt::testing {

/// A whole value of an atomic struct publishes the struct (TST-9).
template <class S>
struct whole_publication<atomic_trace<S>> {
    static S delta(const atomic_trace<S>& value) { return value.value; }
};

/// Of an `atomic<W?>`, the delta that holds the W or the null.
template <hglrt::detail::whole_optional N>
struct whole_publication<atomic_trace<N>> {
    static delta_t<atomic_trace<N>> delta(const atomic_trace<N>& value) {
        return delta_t<atomic_trace<N>>::of(value.value);
    }
};

/// The recording of an eval of an atomic struct `S` as a recording of `S`,
/// to compare with a trace whose cells are `S` (TST-4, TST-5): each whole
/// publication is the delta of every field, from what the publications
/// before it left (TST-9), and the value the result then held is the struct
/// published.
template <class S>
Recording<S> as_struct_recording(const Recording<atomic_trace<S>>& atomic) {
    Recording<S> out{atomic.start, {}, Held<S>{}};
    detail::Publisher<S> publish;
    for (const auto& [at, change] : atomic.entries) {
        // An `atomic<W?>`'s delta holds the optional it published.
        const S& value = [&]() -> const S& {
            if constexpr (std::is_same_v<std::remove_cvref_t<decltype(change)>, S>) {
                return change;
            } else {
                return change.value;
            }
        }();
        out.entries.emplace_back(at, publish(Cell<S>{Whole<S>{value}}));
        out.held->emplace_back(at, value);
    }
    return out;
}

namespace detail {
template <class T>
inline constexpr bool atomic_trace_type = false;
template <class S>
inline constexpr bool atomic_trace_type<atomic_trace<S>> = true;
} // namespace detail

/// Whether `Trace`, a recording or a trace written out, is of an atomic: its
/// cells are of `atomic_trace`.
template <class Trace>
inline constexpr bool atomic_traced =
    detail::atomic_trace_type<typename detail::trace_of<Trace>::type>;

/// Where an eval of an atomic struct, which a `let` may hold, and a trace of
/// the struct's whole values first differ (TST-4): the recording is read as
/// one of the struct (`as_struct_recording`). Found by argument-dependent
/// lookup from `expect_same` and `same`.
template <class S, class Right, class Within = Exactly>
    requires(!atomic_traced<Right>)
std::optional<std::string> difference(const Recording<atomic_trace<S>>& left, const Right& right,
                                      Within within = {}) {
    return difference(as_struct_recording(left), right, within);
}

/// The same, the eval on the right.
template <class Left, class S, class Within = Exactly>
    requires(!atomic_traced<Left>)
std::optional<std::string> difference(const Left& left, const Recording<atomic_trace<S>>& right,
                                      Within within = {}) {
    return difference(left, as_struct_recording(right), within);
}

namespace detail {
/// What each cell of a trace of a struct publishes (TST-9): a delta as it
/// is, each field it changes followed by that field's own writer, and a
/// struct written whole as "a T whole, which replaces what the input
/// held": its delta with every field, each field as its own whole value
/// records it from what that field held (TST-16: "A T published whole is
/// held as its delta too"). Which that is is the delta's property's to
/// say: an atomic field, whose C++ value is its payload's, publishes
/// whole, and its property holds the payload (TYPE-16: "`atomic<V>`: V").
/// Any other field keeps a `Writer` of its held C++ member and its
/// property, which is the member's own `Publisher` where the property is
/// `delta_t` of the member. A field that holds a window as its samples,
/// at any depth, records the window's arrival (TYPE-11, TYPE-16): its
/// writer keeps what each position or entry held across delta and whole
/// cells, so that a whole `xs: []` after an arrival removes it (TIME-7),
/// and a window itself given whole, which names no arrival, fails
/// (`window_written_whole`). `D` is the struct's delta, `delta_t<T>` but for a
/// generic struct applied to an atomic (`applied`).
template <class T, class D>
class StructWriter {
    static constexpr std::size_t count = std::tuple_size_v<std::remove_cvref_t<decltype(fields<T>::members)>>;

    template <std::size_t I>
    using member_t = std::remove_cvref_t<decltype(std::declval<T&>().*std::get<I>(hglrt::detail::members_of<T>))>;

    template <std::size_t I>
    using property_t = typename std::remove_cvref_t<decltype(std::declval<D&>().*
                                                             std::get<I>(hglrt::detail::members_of<D>))>::value_type;

    template <std::size_t I>
    static constexpr bool whole_property = std::is_same_v<property_t<I>, member_t<I>>;

    /// TYPE-5: the member is an optional only because the field may be left out,
    /// and the property is the delta of what it holds.
    template <std::size_t I>
    static constexpr bool left_out_payload =
        hglrt::detail::may_be_left_out<T, I>() && !hglrt::detail::is_nullable_delta<property_t<I>>::value;

    template <std::size_t I, class M = member_t<I>>
    struct written {
        using type = Writer<M, property_t<I>>;
    };
    template <std::size_t I, class M>
        requires left_out_payload<I>
    struct written<I, std::optional<M>> {
        using type = Writer<M, property_t<I>>;
    };
    template <std::size_t I, class M>
        requires left_out_payload<I>
    struct written<I, recursive<M>> {
        using type = Writer<M, property_t<I>>;
    };

    /// What is kept of a field that publishes whole: whether it has a value.
    struct Given {
        bool given = false;
        [[nodiscard]] bool valid() const { return given; }
    };

    // Each field that does not publish whole keeps its writer.
    template <class Indices>
    struct parts_for;
    template <std::size_t... I>
    struct parts_for<std::index_sequence<I...>> {
        using type =
            std::tuple<typename std::conditional_t<whole_property<I>, std::type_identity<Given>, written<I>>::type...>;
    };

  public:
    D operator()(const Cell<T, D>& cell) {
        if (cell.index() == 0) {
            return changed(std::get<0>(cell));
        }
        return whole(std::get<1>(cell).value);
    }

    /// The delta that publishing `value` whole records here.
    D whole([[maybe_unused]] const T& value) {
        given_ = true;
        D change{};
        [&]<std::size_t... I>(std::index_sequence<I...>) {
            (
                [&] {
                    if constexpr (hglrt::detail::may_be_left_out<T, I>()) {
                        // TYPE-5: a null leaves the field out, and what it held goes.
                        if (!(value.*std::get<I>(hglrt::detail::members_of<T>)).has_value()) {
                            if (std::get<I>(parts_).valid()) {
                                change.removed_.emplace(hglrt::detail::field_name<I, D>);
                            }
                            lose(std::get<I>(parts_));
                            return;
                        }
                    }
                    if constexpr (whole_property<I>) {
                        std::get<I>(parts_).given = true;
                        change.*std::get<I>(hglrt::detail::members_of<D>) =
                            value.*std::get<I>(hglrt::detail::members_of<T>);
                    } else if constexpr (left_out_payload<I>) {
                        change.*std::get<I>(hglrt::detail::members_of<D>) =
                            std::get<I>(parts_).whole(*(value.*std::get<I>(hglrt::detail::members_of<T>)));
                    } else {
                        change.*std::get<I>(hglrt::detail::members_of<D>) =
                            std::get<I>(parts_).whole(value.*std::get<I>(hglrt::detail::members_of<T>));
                    }
                }(),
                ...);
        }(std::make_index_sequence<count>{});
        return change;
    }

    /// Keeps what publishing `change` here leaves held, and gives it as
    /// published (`changed_part`).
    D changed(const D& change) {
        given_ = true;
        D made = change;
        [&]<std::size_t... I>(std::index_sequence<I...>) {
            (
                [&] {
                    // TYPE-16i: a field that lost its value holds nothing.
                    if (change.removed_.contains(str{hglrt::detail::field_name<I, D>})) {
                        lose(std::get<I>(parts_));
                    }
                    if (const auto& property = change.*std::get<I>(hglrt::detail::members_of<D>);
                        property.has_value()) {
                        if constexpr (whole_property<I>) {
                            std::get<I>(parts_).given = true;
                        } else {
                            made.*std::get<I>(hglrt::detail::members_of<D>) =
                                std::get<I>(parts_).changed(*property);
                        }
                    }
                }(),
                ...);
        }(std::make_index_sequence<count>{});
        return made;
    }

    /// Whether a field has a value, or, of a struct with none, whether it is given.
    [[nodiscard]] bool valid() const { return count == 0 ? given_ : any_valid(parts_); }
    [[nodiscard]] bool holds() const { return count == 0 ? given_ : any_holds(parts_); }

  private:
    [[maybe_unused]] typename parts_for<std::make_index_sequence<count>>::type parts_{};
    bool given_ = false;
};

/// A struct's cells, with the struct's own delta. Matches every compiler-written
/// struct with a delta (including empty or unbundled structs held inside an
/// abstract struct, TYPE-3).
template <class T>
    requires(written_struct<T> && !std::is_same_v<delta_t<T>, T> &&
             requires { fields<delta_t<T>>::members; })
class Publisher<T> : public StructWriter<T, delta_t<T>> {};

/// An abstract struct's cells (TYPE-3, TST-5): reads each declared field
/// through `abstract_fields<T>::members` when a whole trace cell or an
/// `atomic<T>` recording (`as_struct_recording`) produces `delta<T>`.
template <class T, class D>
class AbstractStructWriter {
    static constexpr std::size_t count =
        std::tuple_size_v<std::remove_cvref_t<decltype(abstract_fields<T>::members)>>;

    template <std::size_t I>
    using member_t = std::tuple_element_t<I, typename abstract_fields<T>::types>;

    template <std::size_t I>
    using property_t = typename std::remove_cvref_t<decltype(std::declval<D&>().*
                                                             std::get<I>(hglrt::detail::members_of<D>))>::value_type;

    template <std::size_t I>
    static constexpr bool whole_property = std::is_same_v<property_t<I>, member_t<I>>;

    /// What is kept of a field that publishes whole: whether it has a value.
    struct Given {
        bool given = false;
        [[nodiscard]] bool valid() const { return given; }
    };

    template <class Indices>
    struct parts_for;
    template <std::size_t... I>
    struct parts_for<std::index_sequence<I...>> {
        using type =
            std::tuple<std::conditional_t<whole_property<I>, Given, Writer<member_t<I>, property_t<I>>>...>;
    };

  public:
    D operator()(const Cell<T, D>& cell) {
        if (cell.index() == 0) {
            return changed(std::get<0>(cell));
        }
        return whole(std::get<1>(cell).value);
    }

    D whole([[maybe_unused]] const T& value) {
        D change{};
        if (!value.held_) {
            return change;
        }
        given_ = true;
        [&]<std::size_t... I>(std::index_sequence<I...>) {
            (
                [&] {
                    const auto& field = std::invoke(std::get<I>(abstract_fields<T>::members), value);
                    if constexpr (whole_property<I>) {
                        std::get<I>(parts_).given = true;
                        change.*std::get<I>(hglrt::detail::members_of<D>) = field;
                    } else {
                        change.*std::get<I>(hglrt::detail::members_of<D>) = std::get<I>(parts_).whole(field);
                    }
                }(),
                ...);
        }(std::make_index_sequence<count>{});
        return change;
    }

    D changed(const D& change) {
        given_ = true;
        D made = change;
        [&]<std::size_t... I>(std::index_sequence<I...>) {
            (
                [&] {
                    // TYPE-16i: a field that lost its value holds nothing.
                    if (change.removed_.contains(str{hglrt::detail::field_name<I, D>})) {
                        lose(std::get<I>(parts_));
                    }
                    if (const auto& property = change.*std::get<I>(hglrt::detail::members_of<D>);
                        property.has_value()) {
                        if constexpr (whole_property<I>) {
                            std::get<I>(parts_).given = true;
                        } else {
                            made.*std::get<I>(hglrt::detail::members_of<D>) =
                                std::get<I>(parts_).changed(*property);
                        }
                    }
                }(),
                ...);
        }(std::make_index_sequence<count>{});
        return made;
    }

    /// Whether a field has a value, or, of a struct with none, whether it is given.
    [[nodiscard]] bool valid() const { return count == 0 ? given_ : any_valid(parts_); }
    [[nodiscard]] bool holds() const { return count == 0 ? given_ : any_holds(parts_); }

  private:
    [[maybe_unused]] typename parts_for<std::make_index_sequence<count>>::type parts_{};
    bool given_ = false;
};

/// An abstract struct's cells, with the struct's own delta (TYPE-3, TST-5).
template <abstract_value T>
    requires(!std::is_same_v<delta_t<T>, T> &&
             requires {
                 abstract_fields<T>::members;
                 fields<delta_t<T>>::members;
             })
class Publisher<T> : public AbstractStructWriter<T, delta_t<T>> {};

/// The cells of a generic struct applied to an atomic, whose delta is the
/// application's (TYPE-3, TYPE-16).
template <class T, class D>
    requires(!std::is_same_v<D, delta_t<T>> && struct_delta<T, D>() && written_struct<T>)
class Writer<T, D> : public StructWriter<T, D> {};
} // namespace detail

} // namespace hglrt::testing

namespace hglrt {

/// The text of a value of an atomic struct is the struct's.
template <class S>
struct value_form<atomic_trace<S>> {
    static std::string text(const atomic_trace<S>& value) { return hglrt::text_of(value.value); }
};

} // namespace hglrt

namespace hglrt {

/// The value schema of a list field in a struct's nominal bundle (TYPE-9):
/// the one hgraph holds the field's temporal form, the `lists` family's
/// `TSL` of the element's form, as, which a bundle's held field must be
/// (hgraph's `TypeRegistry::tsb`): its list of the element's value schema
/// `E`, of `N` positions where it is fixed. A window field's is the growing
/// list of its live samples, whatever its maximum (TYPE-11, hgraph#2163).
/// Only a schema: the struct's
/// value is read and published field by field (`endpoint_read`, `publish`),
/// a list field as its own form does.
template <class E, std::size_t N = hgraph::unbounded_tsl_size>
struct list_value {};

/// The value schema of a tuple field in a struct's nominal bundle (TYPE-9):
/// the one hgraph holds the field's temporal form, the tuple's `UnNamedTSB`,
/// as, which a bundle's held field must be (hgraph's `TypeRegistry::tsb`):
/// its structural bundle of a field for each position `E`, named by the
/// position, `"0"`, `"1"`. Only a schema, as `list_value` is: the struct's
/// value is read and published field by field, a tuple field as its own
/// form does.
template <class... E>
struct tuple_value {};

/// The value schema of a window field whose `V` the window holds whole, a
/// nullable, a collection or a tuple (TYPE-9, TYPE-11): the growing list of
/// its live samples, each as hgraph's value of the C++ type `V`, which is what
/// the field's `TSW<V>` holds. `list_value` would name each sample by its
/// parts, which the window's endpoint does not have.
template <class V>
struct sample_list {};

/// The value schema of a struct's `atomic<S?>` field (TYPE-9, TYPE-16): one
/// value of the C++ type `V`, a `std::optional`, as the field's `TS<V>` holds
/// it. `S?` alone is hgraph's `Optional` of the struct's schema, another form.
template <class V>
struct whole_value {};

namespace detail {
/// A delta that is a type of its own (TYPE-16b), which hgraph holds as one
/// registered scalar, though some name their properties as a struct does
/// (`written_struct`).
template <class T>
inline constexpr bool distinct_delta =
    struct_change<T> || is_list_delta<T>::value || is_tuple_delta<T>::value || is_nullable_delta<T>::value;
template <class K>
inline constexpr bool distinct_delta<set_delta<K>> = true;
template <class K, class V, class D>
inline constexpr bool distinct_delta<dict_delta<K, V, D>> = true;

/// A concrete C++ member type as the value schema of a generic bundle
/// field. These are the same shapes the compiler checks for a named field.
/// A delta is itself, as its `TS` holds it.
template <class T>
struct bundle_value { using type = T; };

template <hgraph::NativeBundleValue T>
struct bundle_value<T> { using type = typename hgraph::native_bundle<T>::schema; };

/// TYPE-18: a type argument may be an ordinary-only struct (e.g. one
/// containing Type). Use the same schema for the argument and its field.
template <written_struct T>
    requires (!hgraph::NativeBundleValue<T> && !distinct_delta<T>)
struct bundle_value<T> { using type = configured<T>; };

// TYPE-6: an indirect edge has an ordinary owner, not a scalar schema.
template <class T>
struct bundle_value<recursive<T>> { using type = configured<recursive<T>>; };

template <>
struct bundle_value<type_value> { using type = configured<type_value>; };

// TYPE-18: if a member needs the ordinary representation, keep the
// complete field in that representation. Collection builders otherwise
// expect each element to have its own native schema.
template <class Field, class Schema, class... Parts>
using collection_schema = std::conditional_t<
    (std::is_same_v<typename bundle_value<Parts>::type, configured<Parts>> || ...), configured<Field>, Schema>;

template <class T>
struct bundle_value<std::optional<T>> {
    using type = collection_schema<std::optional<T>, hgraph::Optional<typename bundle_value<T>::type>, T>;
};

template <class T>
struct bundle_value<list<T>> {
    using type = collection_schema<list<T>, list_value<typename bundle_value<T>::type>, T>;
};

template <class T, std::size_t N>
struct bundle_value<std::array<T, N>> {
    using type = collection_schema<std::array<T, N>, list_value<typename bundle_value<T>::type, N>, T>;
};

template <class... T>
struct bundle_value<std::tuple<T...>> {
    using type = collection_schema<std::tuple<T...>, tuple_value<typename bundle_value<T>::type...>, T...>;
};

template <class K>
struct bundle_value<set<K>> { using type = collection_schema<set<K>, hgraph::Set<K>, K>; };

template <class K, class V>
struct bundle_value<dict<K, V>> {
    using type = collection_schema<dict<K, V>, hgraph::Map<K, typename bundle_value<V>::type>, K, V>;
};

/// Whether a window holds its `V` whole, as the library's own value.
template <class V>
inline constexpr bool whole_sample = is_optional<V>::value || is_tuple<V>::value || is_list<V>::value ||
                                     is_fixed_list<V>::value || is_set<V>::value || is_dict<V>::value;

template <class V, bool Whole = whole_sample<V>>
struct window_value { using type = list_value<typename bundle_value<V>::type>; };
template <class V>
struct window_value<V, true> { using type = sample_list<V>; };
} // namespace detail

template <class T>
using bundle_value = typename detail::bundle_value<T>::type;

/// The value schema of a window field of `V` in a struct's bundle (TYPE-9,
/// TYPE-11). A generic struct's template and a concrete struct both ask it,
/// so that an inherited field has one schema.
template <class V>
using window_value = typename detail::window_value<V>::type;

/// Marks a generic type argument's position in a compile-time nominal struct
/// schema name when value arguments are also present (TYPE-3, TYPE-9).
struct type_arg_slot {};

/// Expands a generic type pack into one `type_arg_slot` per pack member in a
/// compile-time nominal struct schema name (GEN-10, TYPE-3, TYPE-9).
template <class>
using pack_arg_slot = type_arg_slot;

/// Wraps a generic type argument for display naming (`applied_struct_name`).
template <class T>
struct type_arg {};

/// Wraps a generic value argument for compile-time nominal schema naming and
/// display naming (TYPE-3, TYPE-9, GEN-8).
template <auto V>
struct value_arg {};

namespace detail {
template <class T>
struct is_type_tag : std::false_type {};

template <std::size_t N, std::size_t M>
struct is_type_tag<type_tag<N, M>> : std::true_type {};

template <std::int64_t V>
consteval std::size_t signed_decimal_length() noexcept {
    std::uint64_t magnitude = V < 0 ? static_cast<std::uint64_t>(-(V + 1)) + 1U : static_cast<std::uint64_t>(V);
    std::size_t digits = 1;
    while (magnitude >= 10U) {
        magnitude /= 10U;
        ++digits;
    }
    return digits + (V < 0 ? 1U : 0U);
}

template <std::int64_t V>
consteval auto signed_decimal_fixed() noexcept {
    constexpr std::size_t len = signed_decimal_length<V>();
    char buf[len + 1]{};
    std::uint64_t magnitude = V < 0 ? static_cast<std::uint64_t>(-(V + 1)) + 1U : static_cast<std::uint64_t>(V);
    std::size_t pos = len;
    do {
        buf[--pos] = static_cast<char>('0' + (magnitude % 10U));
        magnitude /= 10U;
    } while (magnitude != 0U);
    if constexpr (V < 0) {
        buf[0] = '-';
    }
    return hgraph::fixed_string<len + 1>{buf};
}

template <hgraph::fixed_string Prefix, hgraph::fixed_string Suffix>
consteval auto join_fixed() noexcept {
    constexpr std::size_t a = Prefix.sv().size();
    constexpr std::size_t b = Suffix.sv().size();
    char buf[a + b + 1]{};
    for (std::size_t i = 0; i < a; ++i) {
        buf[i] = Prefix.value[i];
    }
    for (std::size_t i = 0; i < b; ++i) {
        buf[a + i] = Suffix.value[i];
    }
    return hgraph::fixed_string<a + b + 1>{buf};
}

template <auto V>
consteval auto nominal_value_token() noexcept {
    using T = std::remove_cvref_t<decltype(V)>;
    if constexpr (std::same_as<T, bool>) {
        if constexpr (V) {
            return hgraph::fixed_string{"true"};
        } else {
            return hgraph::fixed_string{"false"};
        }
    } else if constexpr (std::integral<T>) {
        return signed_decimal_fixed<static_cast<std::int64_t>(V)>();
    } else if constexpr (std::same_as<T, double>) {
        // TYPE-3, UNIT-13: bit-exact encoding keeps `-0.0` distinct from `0.0`.
        constexpr std::uint64_t bits = std::bit_cast<std::uint64_t>(V);
        constexpr char hex[] = "0123456789abcdef";
        char buf[23]{'f', '6', '4', ':', '0', 'x'};
        for (std::size_t i = 0; i < 16; ++i) {
            buf[6 + i] = hex[(bits >> (60U - i * 4U)) & 0xFU];
        }
        return hgraph::fixed_string<23>{buf};
    } else if constexpr (std::is_enum_v<T>) {
        constexpr auto raw = signed_decimal_fixed<static_cast<std::int64_t>(V)>();
        if constexpr (named_enum<T>) {
            constexpr std::string_view enum_type = hgl_enum(V).type;
            constexpr std::size_t type_len = enum_type.size();
            constexpr std::size_t raw_len = raw.sv().size();
            char buf[5 + type_len + 1 + raw_len + 1]{'e', 'n', 'u', 'm', ':'};
            for (std::size_t i = 0; i < type_len; ++i) {
                buf[5 + i] = enum_type[i];
            }
            buf[5 + type_len] = ':';
            for (std::size_t i = 0; i < raw_len; ++i) {
                buf[5 + type_len + 1 + i] = raw.value[i];
            }
            return hgraph::fixed_string<5 + type_len + 1 + raw_len + 1>{buf};
        } else {
            return join_fixed<hgraph::fixed_string{"enum:"}, raw>();
        }
    } else if constexpr (is_type_tag<T>::value) {
        constexpr std::size_t len = sizeof(V.identity) - 1;
        constexpr auto len_text = signed_decimal_fixed<static_cast<std::int64_t>(len)>();
        constexpr std::size_t len_digits = len_text.sv().size();
        char buf[5 + len_digits + 1 + len + 1]{'t', 'y', 'p', 'e', ':'};
        for (std::size_t i = 0; i < len_digits; ++i) {
            buf[5 + i] = len_text.value[i];
        }
        buf[5 + len_digits] = ':';
        for (std::size_t i = 0; i < len; ++i) {
            buf[5 + len_digits + 1 + i] = V.identity[i];
        }
        return hgraph::fixed_string<5 + len_digits + 1 + len + 1>{buf};
    } else {
        static_assert(!std::same_as<T, T>, "unsupported generic value argument for nominal bundle");
    }
}

template <class Arg>
struct nominal_arg_string;

template <>
struct nominal_arg_string<type_arg_slot> {
    static constexpr auto value = hgraph::fixed_string{"_"};
};

template <auto V>
struct nominal_arg_string<value_arg<V>> {
    static constexpr auto value = nominal_value_token<V>();
};

template <hgraph::fixed_string Name, class... Args>
consteval auto make_nominal_struct_name() noexcept {
    constexpr std::size_t name_len = Name.sv().size();
    constexpr std::size_t arg_count = sizeof...(Args);
    constexpr std::size_t total =
        name_len + 2U + (nominal_arg_string<Args>::value.sv().size() + ...) + (arg_count > 1 ? (arg_count - 1) * 2U : 0U);
    char buf[total + 1]{};
    std::size_t pos = 0;
    for (std::size_t i = 0; i < name_len; ++i) {
        buf[pos++] = Name.value[i];
    }
    buf[pos++] = '<';
    bool first = true;
    const auto append = [&](std::string_view token) {
        if (!first) {
            buf[pos++] = ',';
            buf[pos++] = ' ';
        }
        first = false;
        for (char c : token) {
            buf[pos++] = c;
        }
    };
    (append(nominal_arg_string<Args>::value.sv()), ...);
    buf[pos++] = '>';
    return hgraph::fixed_string<total + 1>{buf};
}

template <class Arg>
std::string display_generic_arg() {
    return type_name<Arg>();
}

template <class T>
std::string display_generic_arg_tag(type_arg<T>) {
    return type_name<T>();
}

template <auto V>
std::string display_generic_arg_tag(value_arg<V>) {
    using T = std::remove_cvref_t<decltype(V)>;
    if constexpr (is_type_tag<T>::value) {
        return std::string{V.spelling, sizeof(V.spelling) - 1};
    } else if constexpr (std::same_as<T, bool>) {
        return text_of(V);
    } else if constexpr (std::integral<T>) {
        return text_of(static_cast<i64>(V));
    } else {
        return text_of(V);
    }
}

template <class Arg>
std::string format_applied_arg() {
    if constexpr (requires { display_generic_arg_tag(Arg{}); }) {
        return display_generic_arg_tag(Arg{});
    } else {
        return display_generic_arg<Arg>();
    }
}
} // namespace detail

/// Compile-time nominal schema name encoding a struct's generic value
/// arguments alongside placeholders for any type arguments (TYPE-3, TYPE-9).
template <hgraph::fixed_string Name, class... Args>
inline constexpr auto nominal_struct_name = detail::make_nominal_struct_name<Name, Args...>();

/// The display name of a concrete application and its ordered generic
/// arguments (type arguments, `type_arg<T>`, or `value_arg<V>`).
template <class... Args>
std::string applied_struct_name(std::string_view name) {
    std::string result{name};
    // GEN-10: an application with no type argument at all, an empty
    // pack and nothing else, is the bare name, as the analyser writes it:
    // `Tagged`, not `Tagged<>`. A fixed argument beside an empty pack
    // stays: `Fixed<i64>`.
    if constexpr (sizeof...(Args) == 0) {
        return result;
    }
    const char* separator = "<";
    ((result += std::exchange(separator, ", "), result += detail::format_applied_arg<Args>()), ...);
    return result + ">";
}

} // namespace hglrt

template <class E, std::size_t N>
struct hgraph::scalar_descriptor<hglrt::list_value<E, N>> {
    [[nodiscard]] static constexpr bool is_concrete() noexcept { return scalar_descriptor<E>::is_concrete(); }
    [[nodiscard]] static const ValueTypeMetaData* value_meta() {
        if constexpr (N == unbounded_tsl_size) {
            return TypeRegistry::instance().list(scalar_descriptor<E>::value_meta());
        } else {
            return TypeRegistry::instance().fixed_list(scalar_descriptor<E>::value_meta(), N);
        }
    }
};

template <class V>
struct hgraph::scalar_descriptor<hglrt::sample_list<V>> {
    [[nodiscard]] static constexpr bool is_concrete() noexcept { return true; }
    [[nodiscard]] static const ValueTypeMetaData* value_meta() {
        return TypeRegistry::instance().list(scalar_descriptor<V>::value_meta());
    }
};

template <class V>
struct hgraph::scalar_descriptor<hglrt::whole_value<V>> {
    [[nodiscard]] static constexpr bool is_concrete() noexcept { return true; }
    [[nodiscard]] static const ValueTypeMetaData* value_meta() { return scalar_descriptor<V>::value_meta(); }
};

template <class S>
struct hgraph::scalar_descriptor<hglrt::omitted_value<S>> : hgraph::scalar_descriptor<S> {};

namespace hglrt::detail {

/// The name of the position `I` of a tuple's bundle, `"0"`, `"1"`, as the
/// emitter names a tuple's `UnNamedTSB` fields.
template <std::size_t I>
inline constexpr auto position_name = signed_decimal_fixed<static_cast<std::int64_t>(I)>();

/// hgraph's structural bundle of the value schemas `E...`, a field for each
/// position, named by it (`tuple_value`).
template <class Indices, class... E>
struct tuple_bundle;
template <std::size_t... I, class... E>
struct tuple_bundle<std::index_sequence<I...>, E...> {
    using type = hgraph::UnNamedBundle<hgraph::Field<position_name<I>, E>...>;
};

/// The temporal form of a tuple member `std::tuple<T...>` held as
/// `tuple_value<E...>`: hgraph's `UnNamedTSB` of each position's own form.
template <class Indices, class Members, class Schemas>
struct tuple_series;
template <std::size_t... I, class... T, class... E>
struct tuple_series<std::index_sequence<I...>, std::tuple<T...>, std::tuple<E...>> {
    using type = hgraph::UnNamedTSB<
        hgraph::Field<position_name<I>, typename hgraph::static_schema_detail::native_ts_field<T, E>::type>...>;
};

} // namespace hglrt::detail

/// A tuple field's held schema is hgraph's structural bundle of its
/// positions (TYPE-9).
template <class... E>
struct hgraph::scalar_descriptor<hglrt::tuple_value<E...>>
    : hgraph::scalar_descriptor<typename hglrt::detail::tuple_bundle<std::index_sequence_for<E...>, E...>::type> {};

/// A generic struct applied to an atomic is, as a value, the struct applied to
/// what the atomic holds (TYPE-9), and has its nominal bundle.
template <class V, class D>
    requires hgraph::NativeBundleValue<V>
struct hgraph::native_bundle<hglrt::applied<V, D>> : hgraph::native_bundle<V> {};

namespace hglrt::detail {
/// The name of `parted`'s bundle: the struct's own in hgraph, in a namespace
/// apart. A generic struct with type arguments or one applied to an atomic
/// keeps its arguments in the name so distinct applications do not collide
/// (TYPE-3, TYPE-9).
template <class T>
struct parted_name {
    static std::string local(const hgraph::ValueTypeMetaData* own) {
        if constexpr (requires {
                          sizeof(type_named<T>);
                          typename type_named<T>::type_arguments;
                      }) {
            return type_name<T>();
        } else {
            return std::string{own->bundle_local_name()};
        }
    }
};
template <class V, class D>
struct parted_name<applied<V, D>> {
    static std::string local(const hgraph::ValueTypeMetaData* own) {
        return std::string{own->bundle_local_name()} + ".applied." + detail::member_name<V, D>();
    }
};
} // namespace hglrt::detail

/// TYPE-3, TIME-9a: it inherits from the bundles of its parents' connections, and
/// is abstract where its struct is, as the ordinary bundle does and is.
template <class T, class Parents, class... F>
struct hgraph::value_schema_descriptor<hglrt::parted<T, Parents, F...>> {
    using parents = static_schema_detail::held_nominal_parents<Parents>;
    [[nodiscard]] static constexpr bool is_concrete() noexcept {
        return parents::is_concrete() && (ts_field_descriptor<F>::is_concrete() && ...);
    }
    [[nodiscard]] static const ValueTypeMetaData* value_meta() {
        const ValueTypeMetaData* own = scalar_descriptor<T>::value_meta();
        return TypeRegistry::instance().bundle(
            "hgl.parted." + std::string{own->bundle_namespace()},
            hglrt::detail::parted_name<T>::local(own),
            {{ts_field_descriptor<F>::field_name(), ts_field_descriptor<F>::ts_meta()->value_schema}...},
            parents::meta(), own->is_abstract_bundle());
    }
};

// ---- Collection fields across hgraph's whole-value boundary ---------------
//
// A struct's value crosses hgraph's value layer whole where hgraph holds it
// as one: the payload of an atomic struct (`TS<S>`), a node's configuration,
// the run's store (TYPE-9, CAP-6, FN-1). hgraph converts between that value
// and the aggregate through `hgraph::native_bundle<S>`, deriving each
// field's schema and its packing from the C++ member's type. It knows a
// scalar, an optional and a nested bundle; a list field's member is a
// `std::array` or an `hglrt::list`, whose value schema is `list_value`
// (above), and hgraph has neither the mapping to that schema nor the access
// to the member. This section supplies both: the field's schema as
// `bundle_value` gives it, its temporal form as the `lists` family's `TSL`
// (list_endpoints.h) of the element's, and its packing and unpacking through
// hgraph's `BundleBuilder`, `ListBuilder` and list views. The temporal form
// of a struct, a `NominalTSB` of its fields, reads and publishes a list field
// through the list's own form; this is only the whole-value boundary
// (docs/hgraph-target.md).

namespace hglrt::detail {

/// `value`, a part of a field, as hgraph's value of its `schema`, and back
/// (below).
template <class T>
hgraph::Value list_member_element(const T& value, const hgraph::ValueTypeMetaData& schema);
template <class T>
T list_member_read(const hgraph::ValueView& view);

/// Pack and read a keyed field as hgraph's ordinary Set or Map (TYPE-9): a
/// key as hgraph's value of its C++ type, an entry as its own value schema.
template <class T>
struct keyed_member;

template <class K>
struct keyed_member<set<K>> {
    static hgraph::Value pack(const set<K>& value, const hgraph::ValueTypeMetaData& schema) {
        hgraph::SetBuilder builder{hgraph::value_type_for_wiring(schema.element_type)};
        for (const K& member : value) {
            static_cast<void>(builder.insert(hgraph::Value{member}.view()));
        }
        return builder.build();
    }

    static set<K> read(const hgraph::ValueView& value) {
        set<K> result;
        for (const auto member : value.as_set()) {
            result.insert(member.template checked_as<K>());
        }
        return result;
    }
};

template <class K, class V>
struct keyed_member<dict<K, V>> {
    static hgraph::Value pack(const dict<K, V>& value, const hgraph::ValueTypeMetaData& schema) {
        hgraph::MapBuilder builder{hgraph::value_type_for_wiring(schema.key_type),
                                   hgraph::value_type_for_wiring(schema.element_type)};
        for (const auto& [key, entry] : value) {
            builder.set_item(hgraph::Value{key}.view(), list_member_element<V>(entry, *schema.element_type).view());
        }
        return builder.build();
    }

    static dict<K, V> read(const hgraph::ValueView& value) {
        dict<K, V> result;
        for (const auto& [key, entry] : value.as_map()) {
            result.emplace(key.template checked_as<K>(), list_member_read<V>(entry));
        }
        return result;
    }
};

/// Whether `T` is a list field's C++ member: a fixed list's `std::array` or
/// a growing list's `hglrt::list`.
template <class T>
inline constexpr bool list_member = is_fixed_list<T>::value || is_list<T>::value;

template <class T>
hgraph::Value list_member_value(const T& value, const hgraph::ValueTypeMetaData& schema);

template <class... T>
hgraph::Value tuple_member_value(const std::tuple<T...>& value, hgraph::ValueTypeRef target);

template <class T>
hgraph::Value list_member_element(const T& value, const hgraph::ValueTypeMetaData& schema) {
    if constexpr (list_member<T>) {
        return list_member_value(value, schema);
    } else if constexpr (is_tuple<T>::value) {
        return tuple_member_value(value, hgraph::value_type_for_wiring(&schema));
    } else if constexpr (is_set<T>::value || is_dict<T>::value) {
        return keyed_member<T>::pack(value, schema);
    } else if constexpr (is_optional<T>::value) {
        // A nullable element's schema is hgraph's `Optional<...>`, not the
        // named scalar hglrt registers `std::optional` as (nullables.h).
        const hgraph::ValueTypeRef binding = hgraph::value_type_for_wiring(&schema);
        hgraph::Value out{binding};
        if (value.has_value()) {
            hgraph::Value payload = list_member_element(*value, *schema.element_type);
            out.begin_mutation().as_mutable_optional().emplace(payload.view());
        }
        return out;
    } else {
        return hgraph::Value{value};
    }
}

/// The list `value`, packed as the value of its `schema`, in `target`.
template <class T>
hgraph::Value list_member_value(const T& value, const hgraph::ValueTypeMetaData& schema,
                                hgraph::ValueTypeRef target) {
    const hgraph::ValueTypeRef element = hgraph::value_type_for_wiring(schema.element_type);
    hgraph::ListBuilder list{element, schema};
    // Each element as the list's value type: libc++ gives an element of a
    // `const std::vector<bool>` as a reference to its bit, which this binds
    // as a `bool` (values.h, `hash_of`).
    for (const typename T::value_type& part : value) {
        list.push_back(list_member_element(part, *schema.element_type));
    }
    return list.build(target);
}

template <class T>
hgraph::Value list_member_value(const T& value, const hgraph::ValueTypeMetaData& schema) {
    return list_member_value(value, schema, hgraph::value_type_for_wiring(&schema));
}

/// The list `view`, unpacked into its C++ value.
template <class T>
T list_member_unpack(const hgraph::ValueView& view) {
    const hgraph::ListView list = view.as_list();
    if constexpr (is_fixed_list<T>::value) {
        T out{};
        for (std::size_t index = 0; index < out.size(); ++index) {
            out[index] = list_member_read<typename T::value_type>(list.at(index));
        }
        return out;
    } else {
        T out;
        out.reserve(list.size());
        for (std::size_t index = 0; index < list.size(); ++index) {
            out.push_back(list_member_read<typename T::value_type>(list.at(index)));
        }
        return out;
    }
}

/// The tuple `value`, packed as hgraph's structural bundle `target` of its
/// positions (`tuple_value`), each position as its own value schema.
template <class... T>
hgraph::Value tuple_member_value(const std::tuple<T...>& value, hgraph::ValueTypeRef target) {
    hgraph::BundleBuilder bundle{target};
    [&]<std::size_t... I>(std::index_sequence<I...>) {
        (bundle.set(I, list_member_element(std::get<I>(value), *bundle.field_binding(I).schema())), ...);
    }(std::index_sequence_for<T...>{});
    return bundle.build();
}

/// The tuple `view`, hgraph's structural bundle of its positions, unpacked
/// into its C++ value.
template <class T>
T tuple_member_unpack(const hgraph::ValueView& view) {
    const auto bundle = view.as_indexed_view();
    return [&]<std::size_t... I>(std::index_sequence<I...>) {
        return T{list_member_read<std::tuple_element_t<I, T>>(bundle.at(I))...};
    }(std::make_index_sequence<std::tuple_size_v<T>>{});
}

template <class T>
T list_member_read(const hgraph::ValueView& view) {
    if constexpr (list_member<T>) {
        return list_member_unpack<T>(view);
    } else if constexpr (is_tuple<T>::value) {
        return tuple_member_unpack<T>(view);
    } else if constexpr (is_set<T>::value || is_dict<T>::value) {
        return keyed_member<T>::read(view);
    } else if constexpr (is_optional<T>::value) {
        const hgraph::OptionalView held = view.as_optional();
        if (!held.has_value()) {
            return std::nullopt;
        }
        return list_member_read<typename T::value_type>(held.value());
    } else {
        return view.template checked_as<T>();
    }
}

// The same conversions between a list member and its temporal field: the
// field's input view or output view of the list's own form.

template <class T, class Input>
T list_member_input(const Input& input);

template <class T, class Input>
T list_member_input_element(const Input& element) {
    if constexpr (list_member<T>) {
        return list_member_input<T>(element);
    } else if constexpr (is_optional<T>::value) {
        const hgraph::OptionalView held = element.value();
        if (!held.has_value()) {
            return std::nullopt;
        }
        return list_member_read<typename T::value_type>(held.value());
    } else {
        return element.value();
    }
}

template <class T, class Input>
T list_member_input(const Input& input) {
    if constexpr (is_fixed_list<T>::value) {
        T out{};
        for (std::size_t index = 0; index < out.size(); ++index) {
            out[index] = list_member_input_element<typename T::value_type>(input[index]);
        }
        return out;
    } else {
        T out;
        const std::size_t size = input.size();
        out.reserve(size);
        for (std::size_t index = 0; index < size; ++index) {
            out.push_back(list_member_input_element<typename T::value_type>(input[index]));
        }
        return out;
    }
}

template <class Output, class T>
void list_member_publish(const Output& output, const T& value) {
    ::hglrt::publisher<typename Output::schema>::whole(output, value, std::source_location::current());
}

} // namespace hglrt::detail

namespace hgraph::static_schema_detail {

/// TYPE-18: a field without a temporal form can still be carried as an
/// ordinary scalar in a whole leaf. Its C++ member remains the original T.
template <class T>
inline constexpr bool native_field_matches<T, ::hglrt::configured<T>> = true;

/// TYPE-9, TYPE-11: the samples of a window, and an `atomic<S?>`, are held as
/// values of the member's own C++ types.
template <class V>
inline constexpr bool native_field_matches<::hglrt::list<V>, ::hglrt::sample_list<V>> = true;
template <class V>
inline constexpr bool native_field_matches<V, ::hglrt::whole_value<V>> = true;
/// TYPE-5: a field that may be left out is an optional of what its schema holds,
/// or a `recursive` of a struct that holds itself (TYPE-6).
template <class V, class S>
inline constexpr bool native_field_matches<std::optional<V>, ::hglrt::omitted_value<S>> = true;
template <class V, class S>
inline constexpr bool native_field_matches<::hglrt::recursive<V>, ::hglrt::omitted_value<S>> = true;

// hgraph matches a `native_bundle` member to its declared field by one
// canonical spelling of each side (`canonical_scalar_schema`, hgraph 0.9.36):
// a standard container and the schema marker it maps to compare equal. The
// runtime's own containers and list schema are not standard ones, so their
// canonical spellings are given here (TYPE-9).

/// An ordinary keyed member: hgraph's Set or Map of its parts.
template <class K>
struct canonical_scalar_schema<::hglrt::set<K>> {
    using type = Set<canonical_scalar_schema_t<K>>;
};
template <class K, class V>
struct canonical_scalar_schema<::hglrt::dict<K, V>> {
    using type = Map<canonical_scalar_schema_t<K>, canonical_scalar_schema_t<V>>;
};

/// A nullable member inside a list or a map: `bundle_value` writes its
/// schema as hgraph's `Optional`.
template <class T>
struct canonical_scalar_schema<std::optional<T>> {
    using type = Optional<canonical_scalar_schema_t<T>>;
};

/// TYPE-10: match a fixed field to the same extent as its `std::array`
/// member. A growing field uses the unbounded extent, distinct from zero.
template <class E, std::size_t N>
struct canonical_scalar_schema<::hglrt::list_value<E, N>> {
    using type = fixed_list_schema<canonical_scalar_schema_t<E>, N>;
};
template <class T>
struct canonical_scalar_schema<::hglrt::list<T>> {
    using type = canonical_scalar_schema_t<::hglrt::list_value<T>>;
};

/// A tuple field matches its `std::tuple` member position by position.
template <class... E>
struct canonical_scalar_schema<::hglrt::tuple_value<E...>> {
    using type = FixedTuple<canonical_scalar_schema_t<E>...>;
};

/// A window's samples and an `atomic<S?>` are spelled as the member is.
template <class V>
struct canonical_scalar_schema<::hglrt::sample_list<V>> {
    using type = canonical_scalar_schema_t<::hglrt::list_value<V>>;
};
template <class V>
struct canonical_scalar_schema<::hglrt::whole_value<V>> {
    using type = canonical_scalar_schema_t<V>;
};

/// The compiler names the window itself in the struct's `NominalTSB`: this is
/// the form hgraph's own mapping gives the samples, as of any other window.
template <class V>
struct native_ts_field<::hglrt::list<V>, ::hglrt::sample_list<V>> {
    using type = TSL<TS<V>>;
};
/// TYPE-6: a recursive atomic child uses its opaque storage on the wire too.
template <class V>
struct native_ts_field<V, ::hglrt::configured<V>> {
    using type = TS<::hglrt::configured<V>>;
};
template <class V>
struct native_ts_field<V, ::hglrt::whole_value<V>> {
    using type = TS<V>;
};
template <class V>
struct native_ts_field<std::optional<V>, ::hglrt::omitted_value<::hglrt::whole_value<std::optional<V>>>> {
    using type = TS<std::optional<V>>;
};
template <class V, class S>
struct native_ts_field<std::optional<V>, ::hglrt::omitted_value<S>> : native_ts_field<V, S> {};
template <class V>
struct native_ts_field<::hglrt::recursive<V>, ::hglrt::omitted_value<::hglrt::whole_value<::hglrt::recursive<V>>>> {
    using type = TS<::hglrt::recursive<V>>;
};
template <class V, class S>
struct native_ts_field<::hglrt::recursive<V>, ::hglrt::omitted_value<S>> : native_ts_field<V, S> {};

/// A list field's temporal form: the `lists` family's `TSL` of the element's
/// own form.
template <class T, std::size_t N, class E>
struct native_ts_field<std::array<T, N>, ::hglrt::list_value<E, N>> {
    using type = TSL<typename native_ts_field<T, E>::type, N>;
};
template <class T, class E>
struct native_ts_field<::hglrt::list<T>, ::hglrt::list_value<E>> {
    using type = TSL<typename native_ts_field<T, E>::type>;
};

/// A tuple field's temporal form: the tuple's `UnNamedTSB` of each
/// position's own form.
template <class... T, class... E>
struct native_ts_field<std::tuple<T...>, ::hglrt::tuple_value<E...>> {
    using type = typename ::hglrt::detail::tuple_series<std::index_sequence_for<T...>, std::tuple<T...>,
                                                         std::tuple<E...>>::type;
};

} // namespace hgraph::static_schema_detail

namespace hgraph::native_bundle_detail {

/// TYPE-3, TYPE-9: an inherited T? specialized to a collection uses the
/// field's collection schema, even if T alone also has a scalar spelling.
template <class T, class Schema>
    requires (::hglrt::detail::list_member<T> || ::hglrt::detail::is_tuple<T>::value || ::hglrt::detail::is_set<T>::value ||
              ::hglrt::detail::is_dict<T>::value)
struct field_access<std::optional<T>, Optional<Schema>> {
    static void pack(BundleBuilder& builder, std::size_t index, const std::optional<T>& value) {
        builder.set(index, ::hglrt::detail::list_member_element(value, *builder.field_binding(index).schema()));
    }

    static std::optional<T> unbox(const ValueView& value) {
        return ::hglrt::detail::list_member_read<std::optional<T>>(value);
    }
};

/// TYPE-18: preserve an ordinary-only field in an atomic descendant (#3088).
template <class T>
struct field_access<T, ::hglrt::configured<T>> {
    static void pack(BundleBuilder& builder, std::size_t index, const T& value) {
        builder.set(index, Value{::hglrt::configured<T>{value}});
    }

    static T unbox(const ValueView& value) {
        return value.checked_as<::hglrt::configured<T>>().held;
    }
};

/// TYPE-11: a window field's samples, oldest first, each one value of `V`.
template <class V>
struct field_access<::hglrt::list<V>, ::hglrt::sample_list<V>> {
    using Member = ::hglrt::list<V>;

    static void pack(BundleBuilder& builder, std::size_t index, const Member& value) {
        const ValueTypeRef field = builder.field_binding(index);
        const auto& schema = *field.schema();
        ListBuilder samples{value_type_for_wiring(schema.element_type), schema};
        for (const V& sample : value) {
            samples.push_back(Value{sample}.view());
        }
        builder.set(index, samples.build(field));
    }

    static Member unbox(const ValueView& value) {
        const ListView held = value.as_list();
        Member samples;
        samples.reserve(held.size());
        for (std::size_t index = 0; index < held.size(); ++index) {
            samples.push_back(held.at(index).template checked_as<V>());
        }
        return samples;
    }
};

/// TYPE-9, TYPE-16: an `atomic<S?>` field, one value of the optional.
template <class V>
struct field_access<V, ::hglrt::whole_value<V>> {
    static void pack(BundleBuilder& builder, std::size_t index, const V& value) {
        builder.set(index, Value{value});
    }

    static V unbox(const ValueView& value) { return value.template checked_as<V>(); }
};

/// TYPE-5: a field that may be left out has no value in the bundle where it is
/// null, and is packed as its schema `S` otherwise. `N` is the member's nullable.
template <class N, class S>
struct omitted_access {
    static constexpr bool whole_optional = std::is_same_v<S, ::hglrt::whole_value<N>>;
    using Held = field_access<std::conditional_t<whole_optional, N, typename N::value_type>, S>;

    static void pack(BundleBuilder& builder, std::size_t index, const N& value) {
        if (!value.has_value()) {
            return;
        }
        if constexpr (whole_optional) {
            Held::pack(builder, index, value);
        } else {
            Held::pack(builder, index, *value);
        }
    }

    static N unbox(const ValueView& value) {
        if (!value.has_value()) {
            return std::nullopt;
        }
        return Held::unbox(value);
    }
};
template <class V, class S>
struct field_access<std::optional<V>, ::hglrt::omitted_value<S>> : omitted_access<std::optional<V>, S> {};
/// TYPE-6: the member of an `atomic<Node>?` whose `Node` holds itself.
template <class V, class S>
struct field_access<::hglrt::recursive<V>, ::hglrt::omitted_value<S>> : omitted_access<::hglrt::recursive<V>, S> {};

/// A keyed field across the whole-value boundary. The authored C++
/// containers are converted by member, using the bundle field's schema.
template <class Member, class Schema>
    requires (!std::is_same_v<Schema, ::hglrt::configured<Member>> &&
              (::hglrt::detail::is_set<Member>::value || ::hglrt::detail::is_dict<Member>::value))
struct field_access<Member, Schema> {
    static void pack(BundleBuilder& builder, std::size_t index, const Member& value) {
        const ValueTypeRef field = builder.field_binding(index);
        builder.set(index, ::hglrt::detail::keyed_member<Member>::pack(value, *field.schema()));
    }

    static Member unbox(const ValueView& value) {
        return ::hglrt::detail::keyed_member<Member>::read(value);
    }
};

/// A fixed list field's member across hgraph's whole-value boundary: packed
/// through hgraph's list builder and read through its list view.
template <class T, std::size_t N, class E>
struct field_access<std::array<T, N>, ::hglrt::list_value<E, N>> {
    using Member = std::array<T, N>;

    static void pack(BundleBuilder& builder, std::size_t index, const Member& value) {
        const ValueTypeRef field = builder.field_binding(index);
        builder.set(index, ::hglrt::detail::list_member_value(value, *field.schema(), field));
    }

    static Member unbox(const ValueView& value) { return ::hglrt::detail::list_member_read<Member>(value); }

    template <class Input>
    static Member read(const Input& input) {
        return ::hglrt::detail::list_member_input<Member>(input);
    }

    template <class Output>
    static void write(const Output& output, const Member& value) {
        ::hglrt::detail::list_member_publish(output, value);
    }
};

/// A tuple field's member across hgraph's whole-value boundary: packed as
/// the structural bundle of its positions and read from its fields.
template <class... T, class... E>
struct field_access<std::tuple<T...>, ::hglrt::tuple_value<E...>> {
    using Member = std::tuple<T...>;

    static void pack(BundleBuilder& builder, std::size_t index, const Member& value) {
        builder.set(index, ::hglrt::detail::tuple_member_value(value, builder.field_binding(index)));
    }

    static Member unbox(const ValueView& value) { return ::hglrt::detail::list_member_read<Member>(value); }
};

/// TYPE-9: a tuple field with a struct in it that has a held form of its own,
/// `tuple<i64, Box<atomic<Order>>>`. hgraph projects the tuple's `UnNamedTSB`
/// from a `Tuple` of its positions (`TypeRegistry::projected_bundle`).
template <class... T, class... E>
struct field_access<std::tuple<T...>, FixedTuple<E...>> : field_access<std::tuple<T...>, ::hglrt::tuple_value<E...>> {};

/// A growing list field's member across hgraph's whole-value boundary.
template <class T, class E>
struct field_access<::hglrt::list<T>, ::hglrt::list_value<E>> {
    using Member = ::hglrt::list<T>;

    static void pack(BundleBuilder& builder, std::size_t index, const Member& value) {
        const ValueTypeRef field = builder.field_binding(index);
        builder.set(index, ::hglrt::detail::list_member_value(value, *field.schema(), field));
    }

    static Member unbox(const ValueView& value) { return ::hglrt::detail::list_member_read<Member>(value); }

    template <class Input>
    static Member read(const Input& input) {
        return ::hglrt::detail::list_member_input<Member>(input);
    }

    template <class Output>
    static void write(const Output& output, const Member& value) {
        ::hglrt::detail::list_member_publish(output, value);
    }
};

} // namespace hgraph::native_bundle_detail
