// The struct a connection was given as, where a graph declares a plain
// abstract one for it (TIME-9a): "A graph passes on the connection that it is
// given, whatever type it declares for it. A node has the type that it
// declares."
//
// The port of a type with a plain abstract struct in it, `Shape` or a
// `list<Shape, 2>`, is hgraph's `Port` of the declared fields: what a node is
// wired to, and what `erased()` gives. Beside it the specialization below
// holds the connection given, `own()`, whose schemas are those of the structs
// themselves. A `Round` given for a `Shape` is so still the `Round`: a graph
// asks its struct (`graph_is`), casts it back (`graph_cast`), and takes its
// whole value for a lifted call (`whole_port`).
//
// A struct, a tuple and a fixed list made of connections hold one for each
// part, as hgraph's structural source does. A growing list and a dictionary
// made in a graph are nodes, and hold what they were given for each key
// beside it (`parts`).
#pragma once

#include <hglrt/collections.h>
#include <hglrt/endpoints.h>
#include <hglrt/failure.h>
#include <hglrt/values.h>

#include <hgraph/types/generated.h>

#include <concepts>
#include <cstddef>
#include <functional>
#include <memory>
#include <optional>
#include <source_location>
#include <type_traits>
#include <typeinfo>
#include <utility>
#include <vector>

namespace hglrt {

namespace detail {

using SchemaMeta = hgraph::TSValueTypeMetaData;

/// What the value bundle `T` of a struct's schema is a schema of: the struct,
/// and of hgraph's held form of a struct (`HeldNominalBundle`, RFC 0046), whose
/// fields' own forms are not the ones its ordinary bundle has, that struct.
template <class T>
struct bundle_origin {
    using type = T;
};
template <class T, class Parents, class... F>
struct bundle_origin<hgraph::HeldNominalBundle<T, Parents, F...>> {
    using type = T;
};
template <class T>
using bundle_origin_t = typename bundle_origin<T>::type;

/// Whether the schema `S` is that of a plain abstract struct.
template <class S>
struct plain_abstract_schema : std::false_type {};
template <class T, class... F>
struct plain_abstract_schema<hgraph::NominalTSB<T, F...>>
    : std::bool_constant<abstract_value<bundle_origin_t<T>>> {};

/// Whether the schema `S` is one, or has one in a child at any depth (TIME-9a.3).
template <class S>
struct abstract_within : std::false_type {};
template <class T, class... F>
struct abstract_within<hgraph::NominalTSB<T, F...>>
    : std::bool_constant<plain_abstract_schema<hgraph::NominalTSB<T, F...>>::value ||
                         (abstract_within<typename F::schema>::value || ...)> {};
template <class... F>
struct abstract_within<hgraph::UnNamedTSB<F...>> : std::bool_constant<(abstract_within<typename F::schema>::value || ...)> {};
template <class C, auto N>
struct abstract_within<hgraph::TSL<C, N>> : abstract_within<C> {};
template <class K, class V>
struct abstract_within<hgraph::TSD<K, V>> : abstract_within<V> {};

/// The schema of an entry of the dictionary, or of an element of the list, `S`.
template <class S>
struct part_schema {
    using type = hgraph::SIGNAL;
};
template <class C, auto N>
struct part_schema<hgraph::TSL<C, N>> {
    using type = C;
};
template <class K, class V>
struct part_schema<hgraph::TSD<K, V>> {
    using type = V;
};
template <class S>
using part_schema_t = typename part_schema<S>::type;

template <class S>
concept plain_abstract = plain_abstract_schema<S>::value;
template <class S>
concept holds_abstract = abstract_within<S>::value;

template <class S>
struct struct_of_schema {
    using type = void;
};
template <class T, class... F>
struct struct_of_schema<hgraph::NominalTSB<T, F...>> : bundle_origin<T> {};
template <class S>
using struct_of_schema_t = typename struct_of_schema<S>::type;

/// Whether a connection of `T` is one where a plain `S` is declared (TYPE-3).
template <class T, class S>
concept given_as = plain_abstract<S> && !std::same_as<T, S> && !std::is_void_v<struct_of_schema_t<T>> &&
                   widens_to<struct_of_schema_t<T>, struct_of_schema_t<S>>;

/// Whether `source` is of another struct than `declared` says, itself or in a
/// part.
bool is_given(const hgraph::WiringPortRef& source, const SchemaMeta* declared);

/// `source` as a node that declares `declared` has it: its own source for each
/// child, and the declared fields alone of a struct given for its parent.
hgraph::WiringPortRef declared_view(const hgraph::WiringPortRef& source, const SchemaMeta* declared);

/// The child of `own`, given for `declared`, that is the child of `declared` at
/// `at`: a struct has each field of its parent, by its name.
hgraph::WiringPortRef given_child(const hgraph::WiringPortRef& own, std::size_t at, const SchemaMeta* declared);

/// `own`, given for `declared`, with `part` for the child of `declared` at `at`
/// (EXPR-15). It keeps its struct, and each other child of it. None where `own`
/// is of no other struct than the declared one.
std::optional<hgraph::WiringPortRef> replaced_given_child(const hgraph::WiringPortRef& own, std::size_t at,
                                                          hgraph::WiringPortRef part, const SchemaMeta* declared);

/// `own`, a connection of the wiring around, in the child graph `child`, whose
/// input `boundary` is that connection as `declared`.
hgraph::WiringPortRef within_child(hgraph::Wiring& child, const hgraph::WiringPortRef& own,
                                   const hgraph::WiringPortRef& boundary, const SchemaMeta* declared);

/// `x is S` (EXPR-34, condition 8) of a connection of the struct `own`, `asked` the schema
/// of S. Fails with `struct.unknown` where an abstract struct leaves it open.
bool struct_is(const SchemaMeta* own, const SchemaMeta* asked, std::source_location where);

/// The names of the nodes whose connection stands for none: an `else` left out
/// (`Never`), and a case that fails (`Unmatched`).
inline constexpr auto never_name = "hgl.never";
inline constexpr auto unmatched_name = "hgl.unmatched";

/// Whether `source` is of a node that stands for none.
bool stands_for_none(const hgraph::WiringPortRef& source);

/// The struct of a connection selected from several, as `Shape::selected` of
/// `hgl_lower` has it (TIME-9a.1): the one that all have, and else the declared
/// type. One that stands for none does not count.
class SelectedStruct {
  public:
    explicit SelectedStruct(const SchemaMeta* declared) : declared_(declared) {}

    /// Takes the struct of one more connection, null of one that stands for none.
    void take(const SchemaMeta* given);
    void take(const hgraph::WiringPortRef& source) { take(stands_for_none(source) ? nullptr : source.schema); }

    /// Whether every connection taken stands for none.
    [[nodiscard]] bool none() const { return selected_ == nullptr; }
    /// The struct that all have, null where the declared type is what is known.
    [[nodiscard]] const SchemaMeta* common() const;

  private:
    const SchemaMeta* declared_;
    const SchemaMeta* selected_ = nullptr;
};

/// Fails where `known`, the struct of a connection that a moving key or index
/// selects, is asked for more than its name.
[[noreturn]] void not_carried(const SchemaMeta* known, std::source_location where);

/// Fails with `struct.unknown` where a struct in `own` has no ordinary value to
/// give (TIME-9a, condition 2).
void check_whole(const hgraph::WiringPortRef& own, std::source_location where);

/// Whether the graph has a whole value of `own` to give, `parts` what it was
/// given for each key where it made it.
bool is_whole(const hgraph::WiringPortRef& own,
              const std::vector<std::pair<hgraph::Value, hgraph::WiringPortRef>>* parts);

/// What is wired for a struct known only as its graph is built.
struct StructWiring {
    /// A connection of it that never ticks.
    hgraph::WiringPortRef (*never)(hgraph::Wiring&);
    /// A connection of `atomic<A>`, `A` an abstract struct it inherits from, of
    /// each whole value of it.
    hgraph::WiringPortRef (*whole)(hgraph::Wiring&, const hgraph::WiringPortRef&, const std::type_info& as);
    /// A connection of `bool`: whether it is valid and has no whole value.
    hgraph::WiringPortRef (*held_back)(hgraph::Wiring&, const hgraph::WiringPortRef&);
};
void register_struct_wiring(const SchemaMeta* schema, StructWiring wiring);
const StructWiring& struct_wiring(const SchemaMeta* schema);

/// The struct wiring of the schema `S`, registered once (structs.h).
template <class S>
void register_given();

/// The connection given for a key of a dictionary, or a position of a growing
/// list, that a graph makes.
using GivenParts = std::vector<std::pair<hgraph::Value, hgraph::WiringPortRef>>;

/// What a port of a type with a plain abstract struct in it holds beside the
/// declared fields, for a child graph that takes it (given_branches.h).
struct GivenPort {
    hgraph::WiringPortRef own;
    std::shared_ptr<const GivenParts> parts;
    /// A part, one of `parts`, in the wiring of the port. Empty where each is
    /// of that wiring already.
    std::function<hgraph::WiringPortRef(const hgraph::WiringPortRef&)> reach;
    const SchemaMeta* known = nullptr;
    bool none = false;
};

} // namespace detail

/// What a key or an index selects from (TIME-9a.1), as `IndexSource` of
/// `hgl_lower` has decided it.
enum class IndexSource {
    /// The one part that the key or the position names.
    fixed,
    /// Every part: a key or an index that moves, or a count from an end that does.
    moving,
    /// Every part where the ordinary index is below zero, which counts from it.
    at_build,
};

/// Whether a selection at `offset` is from every part.
constexpr bool moves(IndexSource source, i64 offset) {
    return source == IndexSource::moving || (source == IndexSource::at_build && offset < 0);
}

/// The connection that `port` was given.
template <class S>
hgraph::WiringPortRef own_source(const hgraph::Port<S>& port) {
    if constexpr (detail::holds_abstract<S>) {
        return port.own();
    } else {
        return port.erased();
    }
}

} // namespace hglrt

/// hgraph's port, of a type with a plain abstract struct in it. It has every
/// member hgraph's own has.
template <class S>
    requires hglrt::detail::holds_abstract<S>
class hgraph::Port<S> {
  public:
    using schema = S;

    Port() noexcept = default;
    Port(const WiringInstance* node, std::vector<std::size_t> path)
        : Port(nullptr, WiringPortRef::peered_source(node, std::move(path), meta())) {}
    Port(Wiring& wiring, const WiringInstance* node, std::vector<std::size_t> path)
        : Port(&wiring, WiringPortRef::peered_source(node, std::move(path), meta())) {}
    Port(Wiring* wiring, const WiringInstance* node, std::vector<std::size_t> path)
        : Port(wiring, WiringPortRef::peered_source(node, std::move(path), meta())) {}
    explicit Port(WiringPortRef source) : Port(nullptr, std::move(source)) {}
    Port(Wiring& wiring, WiringPortRef source) : Port(&wiring, std::move(source)) {}
    /// `source` may be of a struct that inherits from the one declared.
    Port(Wiring* wiring, WiringPortRef source)
        : wiring_(wiring), declared_(hglrt::detail::declared_view(source, meta())) {
        none_ = hglrt::detail::stands_for_none(source);
        if (hglrt::detail::is_given(source, meta())) {
            own_ = std::move(source);
        }
    }
    /// TIME-9a.1: a `Round` given for a `Shape` stays a `Round`.
    template <class T>
        requires hglrt::detail::given_as<T, S>
    Port(const Port<T>& given) : Port(given.wiring(), hglrt::own_source(given)) {
        hglrt::detail::register_given<T>();
    }

    [[nodiscard]] const WiringInstance* node() const noexcept { return declared_.peered_node_or_null(); }
    [[nodiscard]] const std::vector<std::size_t>& path() const noexcept { return declared_.peered_path_or_empty(); }
    [[nodiscard]] GraphEdgeSourceKind output_kind() const noexcept { return declared_.peered_output_kind_or_default(); }
    [[nodiscard]] Wiring* wiring() const noexcept { return wiring_; }
    [[nodiscard]] Wiring& checked_wiring() const {
        if (wiring_ == nullptr) {
            throw std::logic_error("Port does not carry a wiring context");
        }
        return *wiring_;
    }
    template <class Out>
    [[nodiscard]] Port<Out> as() const {
        if constexpr (std::same_as<Out, S>) {
            return *this;
        } else {
            graph_wiring_detail::validate_port_cast_schema<Out>(declared_.schema);
            return Port<Out>{wiring_, declared_};
        }
    }

    /// The connection as a node takes it: the declared fields.
    [[nodiscard]] WiringPortRef erased() const { return declared_; }
    [[nodiscard]] operator WiringPortRef() const { return declared_; }

    /// The connection given.
    [[nodiscard]] const WiringPortRef& own() const { return own_ ? *own_ : declared_; }
    /// What each key was given, where a graph made this of its parts.
    [[nodiscard]] const hglrt::detail::GivenParts* parts() const { return parts_.get(); }
    void set_parts(hglrt::detail::GivenParts parts) {
        parts_ = std::make_shared<const hglrt::detail::GivenParts>(std::move(parts));
    }
    /// One of `parts()` as this port's wiring takes it.
    [[nodiscard]] Port<hglrt::detail::part_schema_t<S>> part(const WiringPortRef& given) const {
        Port<hglrt::detail::part_schema_t<S>> part{wiring_, reach_ ? reach_(given) : given};
        part.none_ = hglrt::detail::stands_for_none(given);
        return part;
    }
    /// True of a connection that stands for none: an `else` left out, or a case
    /// that fails. It has no struct to compare with another's (TIME-9a.1).
    [[nodiscard]] bool stands_for_none() const { return none_; }

    /// The struct of a connection that a moving key or index selects from
    /// connections that all have it, where this port has the declared fields
    /// alone. Null otherwise.
    [[nodiscard]] const TSValueTypeMetaData* known() const { return known_; }
    void set_known(const TSValueTypeMetaData* schema) { known_ = schema; }
    /// The struct of the connection given, null of one that stands for none.
    [[nodiscard]] const TSValueTypeMetaData* given_struct() const {
        return none_ ? nullptr : known_ != nullptr ? known_ : own().schema;
    }
    /// Takes what `selected` says of the connections this is selected from.
    void set_selected(const hglrt::detail::SelectedStruct& selected) {
        none_ = selected.none();
        known_ = selected.common();
    }

    /// What this port holds beside the declared fields.
    [[nodiscard]] hglrt::detail::GivenPort given() const { return {own(), parts_, reach_, known_, none_}; }
    /// Holds what `given`, a port of the wiring around, does, as this port's
    /// wiring, a child of that one, reaches it: a part is captured as it is read.
    void take_given(const hglrt::detail::GivenPort& given) {
        parts_ = given.parts;
        known_ = given.known;
        none_ = given.none;
        if (parts_ != nullptr) {
            reach_ = [child = wiring_, around = given.reach](const WiringPortRef& part) {
                return child->capture_outer_source(around ? around(part) : part);
            };
        }
    }

  private:
    template <class Other>
    friend class Port;

    static const TSValueTypeMetaData* meta() { return schema_descriptor<S>::ts_meta(); }

    Wiring* wiring_{nullptr};
    WiringPortRef declared_{};
    std::optional<WiringPortRef> own_{};
    std::shared_ptr<const hglrt::detail::GivenParts> parts_{};
    std::function<WiringPortRef(const WiringPortRef&)> reach_{};
    const TSValueTypeMetaData* known_{nullptr};
    bool none_{false};
};

namespace hglrt {

/// `shape is Round` of a plain connection in a graph (EXPR-34, condition 8), an
/// ordinary `bool` known as the graph is built. `R` is the schema of the struct
/// asked for.
template <class R, class S>
bool graph_is(const hgraph::Port<S>& port, std::source_location where = std::source_location::current()) {
    if constexpr (detail::holds_abstract<S>) {
        if (port.stands_for_none()) {
            return false;
        }
        if (port.known() != nullptr) {
            return detail::struct_is(port.known(), hgraph::schema_descriptor<R>::ts_meta(), where);
        }
    }
    return detail::struct_is(own_source(port).schema, hgraph::schema_descriptor<R>::ts_meta(), where);
}

/// What `shape as Round` of a plain connection gives in a graph (EXPR-34,
/// condition 9): "`x` itself where its struct is an S, and else one that holds a
/// null".
template <class R>
struct GraphCast {
    std::optional<hgraph::Port<R>> given;

    [[nodiscard]] bool present() const { return given.has_value(); }
    /// The connection, on a path where a null test proves one.
    [[nodiscard]] const hgraph::Port<R>& value() const { return *given; }
};

template <class R, class S>
GraphCast<R> graph_cast(const hgraph::Port<S>& port, std::source_location where = std::source_location::current()) {
    if (!graph_is<R>(port, where)) {
        return {};
    }
    if constexpr (detail::holds_abstract<S>) {
        if (port.known() != nullptr) {
            detail::not_carried(port.known(), where);
        }
    }
    if constexpr (detail::given_as<S, R>) {
        // A `Round` as a `Shape` is given for one, as where a call widens it.
        return {hgraph::Port<R>{port}};
    }
    return {hgraph::Port<R>{port.wiring(), own_source(port)}};
}

} // namespace hglrt
