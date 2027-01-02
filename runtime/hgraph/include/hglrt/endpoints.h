// Core's operations on an endpoint (`hgl/native/endpoints.hgl`; the
// language's TIME-9, core's END-1 to END-10): `valid`, `all_valid`,
// `modified`, `delta_value`, `last_modified`, `invalidate`, `is_active`,
// `activate` and `passivate`.
//
// TIME-9: "`endpoint<T>` is the type of the endpoint of a temporal value of
// T, for a function that takes the endpoint and not its payload ... A call
// gives an `endpoint<T>` parameter a temporal input of the enclosing node by
// its name, a child of one ... or `out`". The generated code gives each of
// these natives the hgraph view the node's hook has for that endpoint, as it
// is: an input `hgraph::In<"name", S>`, its result `hgraph::Out<S>`, or a
// child of either, whose hgraph schema `S` is the view's `schema`. Each is a
// function template over the view's type, named as the compiler names an
// exported native (`fn_` and its name).
//
// What an endpoint publishes in a cycle, `delta<T>` (TYPE-16), is read from
// hgraph's delta by `endpoint_read`, the one place a temporal form says how
// it is read: a scalar's is written here, and each construct lane adds its
// form's (see `endpoint_read` below). How a form is read whole and published
// where it is a part of another (TYPE-9), `whole` and `publisher`, is here
// too, for each form's header to specialize. `delta_value` takes its form from its
// place (ERR-14): `fn_delta_value` is the plain read, and
// `fn_delta_value_checked` the read where the place takes
// `result<delta<T>, error>`, which is `hglrt::result` (failure.h), a
// `std::expected` of the delta and an HGL `error`.
#pragma once

#include <hglrt/checked.h>
#include <hglrt/failure.h>
#include <hglrt/values.h>

#include <hgraph/types/generated.h>

#include <algorithm>
#include <array>
#include <cstddef>
#include <exception>
#include <expected>
#include <format>
#include <initializer_list>
#include <optional>
#include <source_location>
#include <span>
#include <stdexcept>
#include <string>
#include <string_view>
#include <type_traits>
#include <utility>
#include <vector>

namespace hglrt {

/// The hgraph schema of the endpoint view `E`: `TS<i64>` for an
/// `In<"price", TS<i64>>` and for an `Out<TS<i64>>`.
template <class E>
using schema_of = typename std::remove_cvref_t<E>::schema;

namespace detail {

/// The child at `position`, as a connection with its own `schema` (TYPE-9,
/// TIME-9). hgraph's equivalent projection lives in its full wiring front
/// end; this needs only the generated-code interface.
inline hgraph::WiringPortRef projected_child(const hgraph::WiringPortRef& whole, std::size_t position,
                                            const hgraph::TSValueTypeMetaData* schema,
                                            const char* unbound) {
    const auto project = [position](std::vector<std::size_t> path) {
        path.push_back(position);
        return path;
    };
    switch (whole.source_kind()) {
    case hgraph::WiringPortRef::SourceKind::Peered:
        return hgraph::WiringPortRef::peered_source(whole.peered_node(), project(whole.peered_path()),
                                                  schema, whole.peered_output_kind());
    case hgraph::WiringPortRef::SourceKind::Structural:
        return whole.structural_children().at(position);
    case hgraph::WiringPortRef::SourceKind::Boundary:
        return whole.projected_boundary_source(project(whole.boundary_path()), schema);
    case hgraph::WiringPortRef::SourceKind::Delayed:
        return whole.projected_delayed_source(project(whole.delayed_path()), schema);
    case hgraph::WiringPortRef::SourceKind::Null:
        return hgraph::WiringPortRef::null_source(schema);
    case hgraph::WiringPortRef::SourceKind::Unbound:
        break;
    }
    // ERR-1: an unbound connection is an internal fault.
    throw std::logic_error(unbound);
}

} // namespace detail

/// The HGL value a temporal value of the hgraph schema `S` holds whole: T for
/// a scalar `TS<T>`, `std::optional<T>` for a nullable one, and each other
/// form's as its header says.
template <class S>
struct schema_value;

/// `schema_value`'s type.
template <class S>
using schema_value_t = typename schema_value<S>::type;

template <class T>
struct schema_value<hgraph::TS<T>> {
    using type = T;

    static const T& pack(const T& value) { return value; }
    static const T& unpack(const T& stored) { return stored; }
};

/// TYPE-6, TYPE-9: an atomic chain uses opaque storage so its next link
/// does not need the schema being defined. Its HGL value and delta are T.
template <class T>
struct schema_value<hgraph::TS<configured<T>>> {
    using type = T;

    static configured<T> pack(const T& value) { return {value}; }
    static const T& unpack(const configured<T>& stored) { return stored.held; }
};

template <class T>
struct schema_value<hgraph::TS<hgraph::Optional<T>>> {
    using type = std::optional<T>;
};

/// How an endpoint of the hgraph schema `Schema` is read where hgraph's own
/// view does not say it as HGL has it: the extension point of the temporal
/// forms. A construct lane gives its form a specialization of this, beside
/// its form's other code, with
///
///   - `delta_type`, the C++ type of `delta<T>` for the form's T, which is
///     `delta_t<T>` (values.h), and a static `delta(view)` that gives it
///     from what the view published this cycle (END-3, TYPE-16), for
///     `delta_value`; and,
///   - for a collection or a window, a static `all_valid(view)` (END-7,
///     END-9), for `all_valid`; and,
///   - for a form whose endpoint may tick with no delta, a static
///     `has_delta(view)`, whether it has one in the cycle. A window has
///     none at branch entry or on expiry alone (CTRL-2, TYPE-11, ERR-14).
///     A form without it has a delta wherever the endpoint
///     is modified.
///
/// A window's specialization may hold more that its own natives read, what
/// left it in the cycle for `removed_value` among them; those natives are
/// the windows work's, beside these, and named as these are
/// (`fn_removed_value_checked`).
///
/// A form may specialize `valid(view)` when hgraph's own validity includes
/// a collection that has no valid children (END-7). A form that has no specialization is
/// one the target does not write yet, and a call of `delta_value` or
/// `all_valid` of it does not compile.
template <class Schema>
struct endpoint_read;

/// A scalar (END-3: "For a scalar it is the value published"), whose delta
/// is its value: `delta<i64>` is `i64`.
template <class T>
struct endpoint_read<hgraph::TS<T>> {
    using scalar = schema_value<hgraph::TS<T>>;
    using delta_type = schema_value_t<hgraph::TS<T>>;

    /// The value the endpoint holds: an input's typed value, and an output's
    /// as its erased value gives it.
    template <class E>
    static delta_type delta(const E& endpoint) {
        if constexpr (std::is_same_v<std::remove_cvref_t<decltype(endpoint.value())>, T>) {
            return scalar::unpack(endpoint.value());
        } else {
            return scalar::unpack(endpoint.value().template checked_as<T>());
        }
    }
};

/// A nullable scalar (END-3: "For a nullable scalar it is the optional that
/// type gives it, which holds the value published or the null: a published
/// null is `delta<i64?>()` for an `i64?` endpoint, and is no absent
/// delta"): hgraph's `TS<Optional<T>>`, whose published null is a value
/// that holds nothing. Its delta is the nullable's (`nullable_delta`).
template <class T>
struct endpoint_read<hgraph::TS<hgraph::Optional<T>>> {
    using delta_type = delta_t<std::optional<T>>;

    /// The value the endpoint holds: the optional of its payload.
    template <class E>
    static std::optional<T> value(const E& endpoint) {
        const hgraph::OptionalView held = endpoint.value().as_optional();
        if (!held.has_value()) {
            return std::nullopt;
        }
        return held.value().template checked_as<T>();
    }

    template <class E>
    static delta_type delta(const E& endpoint) {
        const hgraph::OptionalView held = endpoint.value().as_optional();
        if (!held.has_value()) {
            return delta_type{};
        }
        return delta_type{held.value().template checked_as<T>()};
    }
};

// ---- A form as a part of another (TYPE-9, TIME-1, TIME-7) ------------------
//
// TYPE-9: "Temporalization recursively maps tuples/structs to child fields,
// lists to child positions, dictionaries to keyed children". A form made of
// parts, a list's elements, a struct's fields, a tuple's positions, reads and
// publishes each part through the part's own form, whichever header writes
// it, by these three traits, which each form specializes beside its other
// code: a scalar's and a nullable's here, a list's in list_endpoints.h, a
// struct's and a tuple's in structs.h. A part whose form has none of them is
// one the target does not write, and its whole does not compile.

namespace detail {
/// Whether `S` is the schema of a nullable scalar, `TS<Optional<T>>`, whose
/// child is not asked by `all_valid` (TIME-9: "an optional child aside: one
/// whose type is `T?` ... is not asked") and reads null where it is not valid
/// (TYPE-15).
template <class S>
struct nullable_schema : std::false_type {};
template <class T>
struct nullable_schema<hgraph::TS<hgraph::Optional<T>>> : std::true_type {};

/// Whether `S` is the endpoint of an `atomic<T?>`, one value of the whole
/// nullable, a `recursive` of a struct that holds itself (nullables.h, TYPE-6).
template <class S>
struct whole_optional_schema : std::false_type {};
template <class T>
struct whole_optional_schema<hgraph::TS<std::optional<T>>> : std::true_type {};
template <class T>
struct whole_optional_schema<hgraph::TS<recursive<T>>> : std::true_type {};

/// The C++ type of a nullable whose endpoint is such a one.
template <class N>
concept whole_optional = whole_optional_schema<hgraph::TS<N>>::value;
} // namespace detail

/// The temporal form of a `V?` whose V has parts, `Quote?` or
/// `tuple<i64, str>?` (TYPE-9: "A temporal `V?` of a composite V has V's
/// temporal form, and may hold a null in place of a V"): V's own form, `S`,
/// with a null mark beside it. The mark is valid only while a null is held and
/// is never false. So V's children are endpoints of their own, and a null is
/// told from a V with no value. What reads and publishes one is in structs.h.
template <class S>
using null_or = hgraph::UnNamedTSB<hgraph::Field<"null", hgraph::TS<hgraph::Bool>>, hgraph::Field<"held", S>>;

namespace detail {
template <class S>
struct nullable_schema<null_or<S>> : std::true_type {};

/// Whether `S` is the form of a `V?` whose V has parts, and V's own form.
template <class S>
struct null_or_schema : std::false_type {};
template <class S>
struct null_or_schema<null_or<S>> : std::true_type {
    using held = S;
};
} // namespace detail

/// The value schema of a struct's field that may be left out, a `V?` of an
/// atomic or a window (TYPE-5, TYPE-14): that of the V, `Schema`, as the field's
/// child holds it. A null in the struct leaves the field unset (structs.h,
/// `detail::may_be_left_out`).
template <class Schema>
struct omitted_value {};

template <class S>
struct schema_value<null_or<S>> {
    using type = std::optional<schema_value_t<S>>;
};

/// How a temporal value of the schema `S` is read whole: a static
/// `read(view)` gives its value, a `schema_value_t<S>`, or nothing where it
/// may not be read whole (TIME-1): a scalar's needs it valid, and a struct, a
/// tuple or a fixed list "requires `all_valid` of it". A form that is no
/// struct, tuple or nullable of one also says with `can_read(view)` whether
/// `read` gives a value, and makes none to tell. A form may also
/// give `read_error(view)`, its message for a failed read (ERR-14).
template <class S>
struct whole;

template <class T>
struct whole<hgraph::TS<T>> {
    static constexpr const char* read_error(const auto&) { return "the child read is not valid"; }

    static bool can_read(const auto& endpoint) { return endpoint.valid(); }

    template <class E>
    static std::optional<schema_value_t<hgraph::TS<T>>> read(const E& endpoint) {
        if (!endpoint.valid()) {
            return std::nullopt;
        }
        return endpoint_read<hgraph::TS<T>>::delta(endpoint);
    }
};

template <class T>
struct whole<hgraph::TS<hgraph::Optional<T>>> {
    static constexpr const char* read_error(const auto&) { return "the nullable read is not valid"; }

    static bool can_read(const auto& endpoint) { return endpoint.valid(); }

    template <class E>
    static std::optional<std::optional<T>> read(const E& endpoint) {
        if (!endpoint.valid()) {
            return std::nullopt;
        }
        return std::optional<std::optional<T>>{
            std::in_place, endpoint_read<hgraph::TS<hgraph::Optional<T>>>::value(endpoint)};
    }
};

/// How a value is published to an output of the schema `S` (TIME-7): a static
/// `whole(out, value, where)` publishes a complete value, a
/// `schema_value_t<S>`, and `change(out, delta, where)` a delta of it, a
/// `endpoint_read<S>::delta_type`, which fails where its form cannot take it.
template <class S>
struct publisher;

template <class T>
struct publisher<hgraph::TS<T>> {
    using type = schema_value_t<hgraph::TS<T>>;

    template <class O>
    static void whole(const O& out, const type& value, std::source_location) {
        out.set(schema_value<hgraph::TS<T>>::pack(value));
    }
    template <class O>
    static void change(const O& out, const type& value, std::source_location where) {
        whole(out, value, where);
    }
};

/// A nullable scalar publishes whole: a value, or a null (TYPE-15: "`return
/// null` for an `i64?` result a null, as `return delta<i64?>()` does"); its
/// delta (`nullable_delta`) holds the same.
template <class T>
struct publisher<hgraph::TS<hgraph::Optional<T>>> {
    template <class O>
    static void whole(const O& out, const std::optional<T>& value, std::source_location) {
        if (value.has_value()) {
            out.set(*value);
        } else {
            out.set(hgraph::Null);
        }
    }
    template <class O>
    static void change(const O& out, const delta_t<std::optional<T>>& delta, std::source_location where) {
        whole(out, delta.value, where);
    }
};

/// The endpoint of a position that a list does not have yet, for
/// `gives_value` and `delta_check`: it holds nothing.
struct not_held {};

namespace detail {

/// Only a growing list can report a resize without a publication (TIME-7).
/// Follow the schemas that propagate that write to their enclosing endpoint.
template <class S>
inline constexpr bool can_resize = false;
template <class C, auto N>
inline constexpr bool can_resize<hgraph::TSL<C, N>> = N == hgraph::unbounded_tsl_size || can_resize<C>;
template <class K, class V>
inline constexpr bool can_resize<hgraph::TSD<K, V>> = can_resize<V>;
template <class T, class... F>
inline constexpr bool can_resize<hgraph::NominalTSB<T, F...>> = (can_resize<typename F::schema> || ...);
template <class... F>
inline constexpr bool can_resize<hgraph::UnNamedTSB<F...>> = (can_resize<typename F::schema> || ...);

/// Whether `E` is a place of an evaluation that holds its writes, a part of
/// what it holds and no view of hgraph's (TIME-7, part_writes.h).
template <class E>
concept staged_place = requires { typename std::remove_cvref_t<E>::staged_place; };

/// Fails where the publication of `delta`, a delta of the form `S`, would fail for
/// what it names: a part that the form has not, at any depth (TYPE-16f, TYPE-16i).
/// An evaluation that holds its writes asks before it records any of it, so that a
/// write that fails leaves those before it as they were (ERR-8). `at` is what the
/// delta is about to be added to, or `not_held`: a growing list's size says what a
/// delta of it may name (TYPE-16e), so it is asked of a form with such a list alone.
/// A form whose delta names parts specializes this beside its `publisher`.
template <class S>
struct delta_check {
    template <class E, class D>
    static void of(const E&, const D&, std::source_location) {}
};

/// How a value is published to the output `O` of the schema `S`: as `publisher`
/// says of the schema, or as the output says itself, which holds the write until
/// its evaluation ends (`KeyedEvaluation`, `WholeEvaluation` or a part of a
/// `PartsEvaluation`).
template <class O, class S>
struct publisher_of {
    using type = publisher<S>;
};
template <class O, class S>
    requires requires { typename O::staged_publisher; }
struct publisher_of<O, S> {
    using type = typename O::staged_publisher;
};

} // namespace detail

/// Publishes `value` to the output `out` as its form does (TIME-7): a
/// complete value of its type whole, and a delta of it as that change.
/// The output can be a temporary child view or a mutable staged evaluation.
template <class O, class V>
void publish(O&& out, const V& value, std::source_location where = std::source_location::current()) {
    using S = schema_of<O>;
    using Form = typename detail::publisher_of<std::remove_cvref_t<O>, S>::type;
    using T = schema_value_t<S>;
    using Given = std::remove_cvref_t<V>;
    using Delta = typename endpoint_read<S>::delta_type;
    [[maybe_unused]] const auto change = [&](const auto& delta) {
        if constexpr (detail::staged_place<O>) {
            if constexpr (detail::can_resize<S>) {
                out.state([&](const auto& at) { detail::delta_check<S>::of(at, delta, where); });
            } else {
                detail::delta_check<S>::of(not_held{}, delta, where);
            }
        }
        Form::change(out, delta, where);
    };
    if constexpr (std::is_same_v<Given, T>) {
        Form::whole(out, value, where);
    } else if constexpr (std::is_same_v<Given, Delta>) {
        change(value);
    } else if constexpr (requires { Form::arrival(out, value); }) {
        // TIME-7, TYPE-11: a window takes a V, which is neither its samples
        // nor, for a nullable V, its delta.
        Form::arrival(out, value);
    } else if constexpr (detail::is_optional<T>::value && detail::is_nullable_delta<Delta>::value) {
        // TYPE-16b: a nullable delta can itself be the ordinary payload.
        // TYPE-16: only a distinct delta of the payload needs wrapping as
        // a change. A payload or null publishes the optional whole.
        if constexpr (std::is_same_v<Given, typename Delta::delta_type> &&
                      !std::is_same_v<Given, typename Delta::payload_type>) {
            change(Delta(value));
        } else {
            Form::whole(out, T(value), where);
        }
    } else if constexpr (std::is_convertible_v<const V&, T> || detail::widens_to<V, T>) {
        Form::whole(out, T(value), where);
    } else {
        static_assert(false, "hglrt: neither a value of the output's type nor its delta");
    }
}

/// Whether what a node publishes to an endpoint of the schema `S` that is not
/// valid makes it valid (TIME-7): `of(endpoint, value)`, for a value or a
/// delta. A complete value does, and so does the delta of a form that
/// publishes whole and of a set or a dictionary, which one that names no
/// change makes valid and empty. A form whose delta can leave it without a
/// value specializes this beside its `publisher`. `endpoint` is what the value
/// is about to be published to, or `not_held`.
template <class S>
struct gives_value {
    template <class E, class V>
    static bool of(const E&, const V&) {
        return true;
    }
};

/// `valid<T>(input: endpoint<T>) -> bool` (END-1, END-7, END-9, END-10):
/// whether the endpoint holds a payload, of a collection whether any child
/// does, of a window whether it holds a value, and of a `ref` parameter
/// whether it has been given a designation. False before the first
/// publication and after an invalidation (END-4).
template <class E>
bool fn_valid(const E& endpoint) {
    if constexpr (requires { endpoint.staged_valid(); }) {
        // TIME-7: a part of a result whose evaluation holds its writes
        // (part_writes.h) answers for every part below it.
        return endpoint.staged_valid();
    } else if constexpr (requires { endpoint_read<schema_of<E>>::valid(endpoint); }) {
        return endpoint_read<schema_of<E>>::valid(endpoint);
    } else {
        return endpoint.valid();
    }
}

/// A logical child of a collection, whether or not it has a view (TIME-1).
/// A missing position or key is an invalid endpoint. Core operations take
/// a child with its own schema as they would take a view.
template <class V>
class Child {
  public:
    /// The child's hgraph schema.
    using schema = typename V::schema;

    /// A child the collection does not hold.
    Child() = default;

    /// The child that `view` is.
    explicit Child(V view) : view_(std::move(view)) {}

    /// The entry of a dictionary that `view` is. Read whole, a dictionary
    /// leaves out an entry that is not valid (TIME-1), so an optional one is
    /// not null there, as a field or a position is (TIME-9).
    [[nodiscard]] static Child entry(V view) {
        Child made{std::move(view)};
        made.entry_ = true;
        return made;
    }

    /// Whether the collection has the child.
    [[nodiscard]] bool present() const noexcept { return view_.has_value(); }

    /// Whether the child is a dictionary's own entry.
    [[nodiscard]] bool is_entry() const noexcept { return entry_; }

    /// The child's view; only where it is `present`.
    [[nodiscard]] const V& view() const { return *view_; }

    /// END-7's `valid` of the child: false where the collection has none.
    [[nodiscard]] bool valid() const { return view_.has_value() && view_->valid(); }

    /// Whether the child published in the cycle.
    [[nodiscard]] bool modified() const { return view_.has_value() && view_->modified(); }

    /// Whether the child is a scalar that was cleared in the cycle.
    [[nodiscard]] bool invalidated() const
        requires requires(const V& view) { view.invalidated(); }
    {
        return view_.has_value() && view_->invalidated();
    }

    /// The time of the publication the child retains; only where it is valid.
    [[nodiscard]] hgraph::DateTime last_modified_time() const { return view_->last_modified_time(); }

    /// The child's own value as its view reads it; only where it is valid.
    [[nodiscard]] decltype(auto) value() const { return view_->value(); }

  private:
    std::optional<V> view_{};
    bool entry_ = false;
};

/// The plain read of a held endpoint raises at the consuming use
/// (ERR-14, ERR-17). Keep the message visible to HGL unchanged.
template <class T>
T read_bound_child(result<T> read, std::source_location where) {
    return require_result(std::move(read), where);
}

namespace detail {

template <class E>
struct is_child : std::false_type {};
template <class V>
struct is_child<Child<V>> : std::true_type {};

/// Whether the endpoint `endpoint`, a view or a `Child`, is there to read: a
/// view always is.
template <class E>
bool present(const E& endpoint) {
    if constexpr (is_child<E>::value) {
        return endpoint.present();
    } else {
        static_cast<void>(endpoint);
        return true;
    }
}

/// Whether the endpoint `endpoint` is a dictionary's own entry (TIME-1).
template <class E>
bool entry(const E& endpoint) {
    if constexpr (requires { endpoint.is_entry(); }) {
        return endpoint.is_entry();
    } else {
        static_cast<void>(endpoint);
        return false;
    }
}

/// The view of the endpoint `endpoint`: a `Child`'s, or the view itself.
template <class E>
decltype(auto) viewed(const E& endpoint) {
    if constexpr (is_child<E>::value) {
        return endpoint.view();
    } else {
        return (endpoint);
    }
}

#ifdef HGLRT_COUNT_COPY_VISITS
/// The work of the reads of a collection, for a test that depends on no time:
/// the slots of a dictionary that a walk reaches, whether or not it takes them,
/// the lookups of one key, and the members, entries, positions and samples that a
/// whole read copies.
struct ReadVisits {
    std::size_t slots = 0;
    std::size_t probes = 0;
    std::size_t copies = 0;
};

/// The counts of the evaluation thread.
inline ReadVisits& read_visits() {
    static thread_local ReadVisits visits;
    return visits;
}
#endif

inline void count_slot() {
#ifdef HGLRT_COUNT_COPY_VISITS
    ++read_visits().slots;
#endif
}
inline void count_probe() {
#ifdef HGLRT_COUNT_COPY_VISITS
    ++read_visits().probes;
#endif
}
inline void count_copy() {
#ifdef HGLRT_COUNT_COPY_VISITS
    ++read_visits().copies;
#endif
}

/// Whether the endpoint `view` can be read whole: a struct or a tuple whose
/// every part can, a nullable always (null where it is not valid), and any other
/// as its own form says (`whole`). It makes no value, but for a part whose writes
/// the evaluation holds. Defined in structs.h.
template <class E>
bool readable(const E& view);

/// The endpoint `endpoint` read whole (TIME-1, TIME-7): what the writes of its
/// evaluation have made of it where it holds them, and what hgraph holds
/// otherwise.
template <class E>
std::optional<schema_value_t<schema_of<E>>> read_whole(const E& endpoint) {
    if constexpr (requires { endpoint.staged_whole(); }) {
        return endpoint.staged_whole();
    } else {
        return ::hglrt::whole<schema_of<E>>::read(endpoint);
    }
}

/// The view of an endpoint `E`, unwrapped from a `Child`.
template <class E>
using viewed_t = std::remove_cvref_t<decltype(viewed(std::declval<const E&>()))>;

} // namespace detail

/// How the place of a checked read takes its value (ERR-14). The admitted
/// forms also allow the optional child that its parent's all_valid admits
/// (TIME-9).
enum class read_as { value, result, admitted_value, admitted_result };

/// Read the endpoint whole (TIME-1, FN-12). An unset read raises
/// value.unset_read or gives an err with that code where the place takes a
/// result (ERR-14). A published null is a value in the outer optional (TYPE-15).
template <read_as As = read_as::value, class E>
auto checked_whole(const E& endpoint, std::source_location where = std::source_location::current()) {
    using S = schema_of<E>;
    using T = schema_value_t<S>;
    auto read = detail::read_whole(endpoint);
    if constexpr (As == read_as::admitted_value || As == read_as::admitted_result) {
        // TIME-9: a field or position the parent holds reads as null when
        // invalid. A missing position or an invalid dictionary entry fails.
        if constexpr (detail::nullable_schema<S>::value || detail::whole_optional_schema<S>::value) {
            if (detail::present(endpoint) && !detail::entry(endpoint) && !fn_valid(endpoint)) {
                read.emplace();
            }
        }
    }
    constexpr bool as_result = As == read_as::result || As == read_as::admitted_result;
    if (!read.has_value()) {
        const char* message = "a value read whole that may not be read whole there";
        if constexpr (detail::is_child<E>::value) {
            message = "the child read has no complete value";
        } else if constexpr (requires { whole<S>::read_error(endpoint); }) {
            message = whole<S>::read_error(endpoint);
        }
        if constexpr (as_result) {
            return result<T>{detail::unset_result(message)};
        }
        unset_read(message, where);
    }
    if constexpr (as_result) {
        return result<T>{std::move(*read)};
    } else {
        return std::move(*read);
    }
}

/// Read whole a field whose `?` says only that it may be left out, an `atomic<V>?`
/// or a window's. The endpoint is that of what is under the mark, and the value a
/// nullable of what that holds (TYPE-14, TYPE-6). In an admitted form it is null
/// where it is not valid and its parent holds it (TIME-9). Otherwise an unset
/// one fails, or gives an err, as `checked_whole` does (ERR-14).
template <read_as As = read_as::value, class E>
auto optional_whole(const E& endpoint, std::source_location where = std::source_location::current()) {
    using N = typename nullable_of<schema_value_t<schema_of<E>>>::type;
    constexpr bool as_result = As == read_as::result || As == read_as::admitted_result;
    using R = std::conditional_t<as_result, result<N>, N>;
    if constexpr (As == read_as::admitted_value || As == read_as::admitted_result) {
        if (detail::present(endpoint) && !detail::entry(endpoint) && !fn_valid(endpoint)) {
            return R{N{}};
        }
    }
    if constexpr (as_result) {
        auto read = checked_whole<read_as::result>(endpoint, where);
        return read.has_value() ? R{N{*std::move(read)}} : R{std::unexpected(std::move(read).error())};
    } else {
        return R{checked_whole(endpoint, where)};
    }
}

namespace detail {

/// How a reader of a fixed list stands to the list it is given this cycle
/// (TIME-10, TYPE-16e.1, END-3, END-10), as the designation it observes says:
/// `kept`, the same list, whose publications are the reader's own; `bound`,
/// a list given to a reader that held none, which observes it from nothing;
/// and `switched`, another list given to a reader that held one, which
/// samples every valid position, a window's first arrival included.
enum class taking { kept, bound, switched };

/// The standing where the designation `modified` (it was set or set again) and
/// the reader `held` a designation before this cycle.
inline taking taking_of(bool modified, bool held) {
    return !modified ? taking::kept : (held ? taking::switched : taking::bound);
}

} // namespace detail

/// An ERR-14 child binding or its parent input borrowed by a value helper
/// (FN-14, FN-17). The calling scope retains both for the duration of the call.
template <class S>
class BoundChild {
    using View = hgraph::In<"", S>;

  public:
    /// Borrow a generated selector for the duration of the call. `mode` is
    /// the capturing reader's standing to the list the child was taken from
    /// (TIME-10, END-8): where it was given the list this cycle, a valid
    /// position reads as modified and has its delta in the helper, as it does
    /// where it is bound.
    template <class Select>
        requires (!std::is_same_v<std::remove_cvref_t<Select>, BoundChild>
                  && std::is_invocable_v<const Select&, std::source_location>)
    BoundChild(Select& select, detail::taking mode = detail::taking::kept)
        : select_(&select), taking_(mode), project_([](const void* binding, std::source_location at,
                                                               [[maybe_unused]] bool reads) {
        const auto& bound = *static_cast<const Select*>(binding);
        const auto child = [&] {
            // A child bound through a nullable is told whether its value is read.
            if constexpr (std::is_invocable_v<const Select&, std::source_location, bool>) {
                return bound(at, reads);
            } else {
                return bound(at);
            }
        }();
        if (!detail::present(child)) {
            return Child<View>{};
        }
        const auto& view = detail::viewed(child);
        // A helper reads a dictionary's entry as its caller does (TIME-9).
        const auto borrowed = [&](View held) {
            return detail::entry(child) ? Child<View>::entry(std::move(held)) : Child<View>{std::move(held)};
        };
        // Collection fields can name their view, but the helper only
        // needs the schema and the same underlying input endpoint.
        if constexpr (std::is_base_of_v<hgraph::TSInputView, detail::viewed_t<decltype(child)>>) {
            return borrowed(View{view.borrowed_ref()});
        } else {
            return borrowed(View{view.base().borrowed_ref()});
        }
    }) {}

    /// Borrow the parent input of a child that the helper binds.
    template <hgraph::fixed_string Name, auto... Policy>
    BoundChild(const hgraph::In<Name, S, Policy...>& input, detail::taking mode = detail::taking::kept)
        : select_(&input), taking_(mode), project_([](const void* binding, std::source_location, bool) {
            const auto& view = *static_cast<const hgraph::In<Name, S, Policy...>*>(binding);
            return Child<View>{View{view.base().borrowed_ref()}};
        }) {}

    /// Resolve the selected endpoint at this consuming use. Where the use
    /// `reads` a value, a null held on the way to the child fails it
    /// (`value.null`); an operation that asks about the endpoint reads none
    /// (TIME-9, ERR-12).
    [[nodiscard]] Child<View> operator()(std::source_location at, bool reads = false) const {
        return project_(select_, at, reads);
    }

    /// The capturing reader's standing to the child's list this cycle
    /// (TIME-10, END-8).
    [[nodiscard]] detail::taking taking() const { return taking_; }

    /// Whether the reader was given the child's list this cycle: `modified`
    /// reads a valid position as modified.
    [[nodiscard]] bool sampled() const { return taking_ != detail::taking::kept; }

  private:
    const void* select_;
    detail::taking taking_ = detail::taking::kept;
    Child<View> (*project_)(const void*, std::source_location, bool);
};

/// `all_valid<T>(input: endpoint<T>) -> bool` (END-7, END-9): whether every
/// element, field or entry of a collection is valid, one level deep, and
/// whether a window holds at least its minimum, as the form's
/// `endpoint_read` says. TIME-9: "`all_valid` takes only a collection or a
/// window; another endpoint is rejected (`endpoint.argument`)", so a scalar
/// has none.
template <class E>
    requires requires(const E& endpoint) { endpoint_read<schema_of<E>>::all_valid(endpoint); }
bool fn_all_valid(const E& endpoint) {
    return endpoint_read<schema_of<E>>::all_valid(endpoint);
}

namespace detail {


/// Whether `S` is, or has in it, a dictionary whose entries can have a size and
/// no value.
template <class S>
inline constexpr bool sized_entries = false;
template <class K, class V>
inline constexpr bool sized_entries<hgraph::TSD<K, V>> = can_resize<V>;
template <class C, auto N>
inline constexpr bool sized_entries<hgraph::TSL<C, N>> = sized_entries<C>;
template <class T, class... F>
inline constexpr bool sized_entries<hgraph::NominalTSB<T, F...>> = (sized_entries<typename F::schema> || ...);
template <class... F>
inline constexpr bool sized_entries<hgraph::UnNamedTSB<F...>> = (sized_entries<typename F::schema> || ...);

/// Whether a write to a valid composite published a change (TIME-7, END-5).
bool published_change(const hgraph::TSInputView& view);
bool published_change(const hgraph::TSOutputView& view);

/// TIME-3: false where the cycle took no value from `view`, of a form with
/// `sized_entries`, and gave it none, so that it is as valid as it was. It asks
/// only what the cycle wrote.
bool value_moved(const hgraph::TSInputView& view);

/// END-7: whether `data` holds a value, where a dictionary in it, at any depth,
/// holds one if it is empty or has an entry with a value. hgraph calls one valid
/// whatever its entries hold, also where each has only the size of a list.
[[nodiscard]] bool holds_entry_value(const hgraph::TSDataView& data);

/// TIME-7, END-5: the keys of `dictionary`, whose entries can have the size of a
/// list and no value, that held a value before the cycle and hold none now, for
/// a reader that did not move. hgraph lists the key of such an entry as it
/// leaves, with a value or not, and not as it loses its last value.
[[nodiscard]] std::vector<hgraph::Value> keys_that_lost_a_value(const hgraph::TSInputView& dictionary);
[[nodiscard]] std::vector<hgraph::Value> keys_that_lost_a_value(const hgraph::TSOutputView& dictionary);

/// CTRL-13.2: whether the entry at `slot` of `dictionary`, which a reader left in
/// the cycle `now`, held a value before the cycle, where hgraph says it was
/// published. An entry with only the size of a list held none.
[[nodiscard]] bool entry_was_held(const hgraph::TSDataView& dictionary, std::size_t slot, hgraph::DateTime now);

/// Whether the dictionary entry `entry` holds a value now, by the same measure.
[[nodiscard]] bool entry_is_held(const hgraph::TSInputView& entry);

/// CTRL-13: the data that the reader of `view` had there before the cycle, where a
/// selection samples in it: of the source that it left, or of the one that it has
/// already. What either did in the cycle is in the data's own record. None where
/// it had no source, and where nothing is sampled.
[[nodiscard]] hgraph::TSDataView shown_before(const hgraph::TSInputView& view);

/// CTRL-13.1, CTRL-13.2: whether the reader of `child`, which a selection samples in
/// the cycle, held a value there before it, of the whole or of a part. False of a
/// first source.
[[nodiscard]] bool held_a_value(const hgraph::TSInputView& child);

} // namespace detail

/// `modified<T>(input: endpoint<T>) -> bool` (END-2): whether the endpoint
/// published in the current cycle, an equal value included. END-2: "An
/// input is not modified without being valid", and END-4: "An explicit
/// `modified(input)` guard is false on that transition", the cycle it is
/// invalidated in, so it is false for an endpoint that is not valid, as
/// hgraph's own is for a scalar.
template <class E>
bool fn_modified(const E& endpoint) {
    if (!endpoint.modified()) {
        return false;
    }
    if constexpr (detail::can_resize<schema_of<E>>) {
        const auto published = [&] {
            const auto& view = detail::viewed(endpoint);
            if constexpr (requires { view.base(); }) {
                return detail::published_change(view.base());
            } else {
                return detail::published_change(view);
            }
        };
        if constexpr (detail::sized_entries<schema_of<E>>) {
            // The change first: it asks what the cycle wrote, and the validity
            // can ask every entry.
            return endpoint.valid() && published() && fn_valid(endpoint);
        } else {
            return fn_valid(endpoint) && published();
        }
    } else {
        return fn_valid(endpoint);
    }
}

/// `modified` of an endpoint a reader was given the list of this cycle
/// (`sampled`, TIME-10, TYPE-11, END-8): a valid one is modified for it, quiet
/// as it may be.
template <class E>
bool fn_modified_sampled(const E& endpoint, bool sampled) {
    return fn_modified(endpoint) || (sampled && fn_valid(endpoint));
}

/// The C++ type of the delta of the endpoint view `E`, `delta<T>`.
template <class E>
using endpoint_delta_t = typename endpoint_read<schema_of<E>>::delta_type;

/// Whether the endpoint `endpoint` has a delta in the current cycle: it is
/// modified, and its form says it has one (`endpoint_read::has_delta`).
template <class E>
bool has_delta(const E& endpoint) {
    if (!fn_modified(endpoint)) {
        return false;
    }
    if constexpr (requires { endpoint_read<schema_of<E>>::has_delta(endpoint); }) {
        return endpoint_read<schema_of<E>>::has_delta(endpoint);
    } else {
        return true;
    }
}

namespace detail {

/// Whether the child endpoint `child` lost its value in the current cycle
/// (END-4). hgraph's `modified` is false of one that did.
template <class E>
bool cleared_in_cycle(const E& child) {
    if (!present(child)) {
        return false;
    }
    const auto& view = viewed(child);
    const auto cleared = [&](const auto& data) {
        return data.valid() && data.tracking().cleared_at(view.evaluation_time());
    };
    if constexpr (requires { view.base().data_view(); }) {
        return cleared(view.base().data_view());
    } else {
        return cleared(view.data_view());
    }
}

/// Whether `endpoint` ticks in the cycle for one reason alone: values left a
/// window it is or holds (TYPE-11, END-9). It was valid before, and its delta
/// names no change. A form that is or can hold a window has the
/// `endpoint_read::only_departures` this asks.
template <class E>
bool only_departures(const E& endpoint) {
    if constexpr (requires { endpoint_read<schema_of<E>>::only_departures(endpoint); }) {
        return present(endpoint) && endpoint_read<schema_of<E>>::only_departures(endpoint);
    } else {
        return false;
    }
}

/// `only_departures` of the parts of an endpoint that holds a window, asked
/// one part at a time: some part ticks for that reason, and no other changed.
class Departures {
  public:
    /// Take the next part. False where it changed in another way.
    template <class E>
    bool take(const E& part) {
        if (only_departures(part)) {
            some_ = true;
            return true;
        }
        return !present(part) || (!viewed(part).modified() && !cleared_in_cycle(part));
    }

    [[nodiscard]] bool some() const { return some_; }

  private:
    bool some_ = false;
};

/// `held_a_value` of the endpoint `child`. An output is not sampled.
template <class E>
bool child_held_a_value(const E& child) {
    const auto& view = viewed(child);
    if constexpr (requires { held_a_value(view); }) {
        return held_a_value(view);
    } else if constexpr (requires { held_a_value(view.base()); }) {
        return held_a_value(view.base());
    } else {
        return false;
    }
}

/// Whether its parent's delta has an update for the child `child` (TIME-7,
/// TYPE-16c, core's END-5): it "ends valid and has a delta in the cycle", and
/// "that delta must name a change, or the child must have become valid".
/// A reader can move to a set with the members it held (CTRL-13.1), and so to
/// what holds such a set. A form that can be or hold one has the
/// `endpoint_read::names_change` this asks.
template <class E>
bool has_update(const E& child) {
    if (!has_delta(child) || only_departures(child)) {
        return false;
    }
    if constexpr (requires { endpoint_read<schema_of<E>>::names_change(child); }) {
        return endpoint_read<schema_of<E>>::names_change(child) || !child_held_a_value(child);
    } else {
        return true;
    }
}

/// Whether the part `part` keeps the update of what holds it, for `names_change`:
/// it has one itself, or it is a window that is sampled, which ticks with no
/// delta. A `publish` that crosses a feedback writes such a sample to a reader
/// that did not move, and both sides give the same (SVC-53).
template <class E>
bool keeps_update(const E& part) {
    return has_update(part) || (fn_modified(part) && !has_delta(part) && !only_departures(part));
}

/// What a reader held of a child as the cycle began, where the child has no
/// value now (END-3, CTRL-13.2, TIME-10, TYPE-16i).
enum class Before {
    /// The child's source is the one it had. The reader lost what that source
    /// lost in the cycle. A sample of the same source changes nothing here.
    Unmoved,
    /// The reader moved in the cycle, from a source that held a value there.
    Held,
    /// The reader held nothing: it was given its first source in the cycle, as
    /// a branch is entered (CTRL-2), or moved from one that had no value there,
    /// or the child has shown it no value yet.
    Nothing,
};

/// What the reader of the input `parent` held of its child `index`, which has
/// no value now.
[[nodiscard]] Before before_cycle(const hgraph::TSInputView& parent, std::size_t index);

/// What a reader held of a list before the cycle in which it is sampled: the size,
/// and each position that held a value.
struct ListBefore {
    std::size_t size{0};
    std::vector<std::size_t> held{};
};

/// What the reader of `list` held before a selection gave it that list in this
/// cycle, another one or the one that it had already (CTRL-13.2, CTRL-13.4). None
/// where nothing is sampled, or it held nothing.
[[nodiscard]] std::optional<ListBefore> list_before(const hgraph::TSInputView& list);

/// Keeps, for the cycle, that `part` of the output of a struct, a tuple or a
/// list, which holds no value now and was not cleared in the cycle, held none before it. A
/// reader that moves asks it once the part is written (END-3, CTRL-13.2).
void remember_vacant(const hgraph::TSOutputView& part);

/// Keeps, for the cycle, what a reader that moves asks of `target`, an output that
/// the library is about to write by its schema: that a part with none of its own had
/// no value, or whether a growing list had one. The parts of a struct, a tuple or a
/// fixed list answer for it (CTRL-13.2, CTRL-13.6). Called before the first write.
void remember_first_value(const hgraph::TSOutputView& target);

/// Which parts of its source a copy writes.
enum class Copied { Changed, All };

/// [`remember_vacant`] of each part with none of its own that a copy of `source` to `target`, an
/// output with storage of its own, is about to write. hgraph writes it, with no
/// view of a part that the library makes.
void remember_vacant_parts(const hgraph::TSOutputView& target, const hgraph::TSInputView& source, Copied copied);

/// hgraph's `forward_delta`, after [`remember_vacant_parts`]. A copy whose
/// target can be a struct or a tuple, or hold one, is made through this.
void forward_change(const hgraph::TSOutputView& target, const hgraph::TSInputView& source);

/// [`before_cycle`] of the child `index` of the endpoint `parent`, a view or a
/// `Child` (TIME-9: a struct in a list, read by itself). An output does not
/// move.
template <class E>
Before child_before_cycle(const E& parent, std::size_t index) {
    if (!present(parent)) {
        return Before::Unmoved;
    }
    const auto& view = viewed(parent);
    if constexpr (requires { before_cycle(view, index); }) {
        return before_cycle(view, index);
    } else if constexpr (requires { before_cycle(view.base(), index); }) {
        return before_cycle(view.base(), index);
    } else {
        return Before::Unmoved;
    }
}

/// Whether `part`, of any form, which has no value now, held one before the cycle
/// and lost it in the cycle (END-3, TYPE-16i). The data of the output that `part`
/// reads says so: hgraph stamps what it clears with the cycle, and the library
/// keeps which parts held nothing before their first write. So each reader gets
/// the same answer, a passive one too, however often it asks
/// (docs/design/delta-builder.md).
[[nodiscard]] bool lost_its_value(const hgraph::TSInputView& part);
[[nodiscard]] bool lost_its_value(const hgraph::TSOutputView& part);

/// What `ask` says of the hgraph view under `child`, a view or a `Child`, and
/// false of one that is not there. `ask` names its result type, so that the test
/// for `base()` can fail without an error.
template <class E, class F>
bool ask_child(const E& child, F ask) {
    if (!present(child)) {
        return false;
    }
    const auto& view = viewed(child);
    if constexpr (requires { ask(view.base()); }) {
        return ask(view.base());
    } else {
        return ask(view);
    }
}

/// [`lost_its_value`] of a child. One that is not there lost none.
template <class E>
bool child_lost_its_value(const E& child) {
    return ask_child(
        child, [](const auto& part) -> decltype(lost_its_value(part)) { return lost_its_value(part); });
}

/// Whether the writer of `part`, a position of a list, recorded in this cycle that
/// it held no value before its first write (`remember_vacant`). A value that came
/// and went since is no loss (TIME-7, TYPE-16e.1).
[[nodiscard]] bool held_nothing(const hgraph::TSInputView& part);
[[nodiscard]] bool held_nothing(const hgraph::TSOutputView& part);

/// [`held_nothing`] of a child. One that is not there has no record.
template <class E>
bool child_held_nothing(const E& child) {
    return ask_child(
        child, [](const auto& part) -> decltype(held_nothing(part)) { return held_nothing(part); });
}

/// Whether the delta of `parent` names its child `child`, at `index`, in
/// `removed` (TYPE-16i): it has no value, and the reader held one before the
/// cycle (END-3). A reader that moved lost what the source it left held there,
/// whatever the new source did (CTRL-13.2). One that did not move lost what the
/// child's own source lost, which a parent assembled from connections asks of
/// each child's.
template <class P, class E>
bool lost(const P& parent, const E& child, std::size_t index) {
    if (fn_valid(child)) {
        return false;
    }
    const Before before = child_before_cycle(parent, index);
    return before == Before::Held || (before == Before::Unmoved && child_lost_its_value(child));
}

} // namespace detail

/// `delta_value<T>(input: endpoint<T>) -> delta<T>` (END-3), read where its
/// place is no `result`: what the endpoint published in the current cycle,
/// as the form's `endpoint_read` gives it. ERR-14: "elsewhere it gives the
/// delta, and the read fails with that code where there is none", the code
/// `value.unset_read`: where the endpoint is not modified in the cycle, not
/// valid among it, or ticks with no delta. END-3: "The checker must prove
/// `x` is valid and modified at the call".
template <class E>
    requires requires(const E& endpoint) { endpoint_read<schema_of<E>>::delta(endpoint); }
endpoint_delta_t<E> fn_delta_value(const E& endpoint,
                                   std::source_location where = std::source_location::current()) {
    if (!has_delta(endpoint)) {
        unset_read("the delta of an endpoint that has none in the cycle is read", where);
    }
    return endpoint_read<schema_of<E>>::delta(endpoint);
}

/// `delta_value<T>(input: endpoint<T>)` where its place expects
/// `result<delta<T>, error>` (ERR-14): "`ok` of the delta, or `err` coded
/// `value.unset_read` where the endpoint has no delta in the cycle". For
/// every form but a window it is `ok` wherever the endpoint
/// is modified, so core's `record` reads every delta so.
template <class E>
    requires requires(const E& endpoint) { endpoint_read<schema_of<E>>::delta(endpoint); }
result<endpoint_delta_t<E>> fn_delta_value_checked(const E& endpoint) {
    if (!has_delta(endpoint)) {
        return detail::unset_result("the delta of an endpoint that has none in the cycle is read");
    }
    return endpoint_read<schema_of<E>>::delta(endpoint);
}

/// `last_modified<T>(input: endpoint<T>) -> datetime?` (END-6): the
/// evaluation time of the publication the endpoint retains, an equal one's
/// own time included, kept through silence; "null while the endpoint is
/// invalid, including before its first publication and after
/// invalidation". Of a `ref` parameter, when it was last given a
/// designation (END-10).
template <class E>
std::optional<datetime> fn_last_modified(const E& endpoint) {
    if (!fn_valid(endpoint)) {
        return std::nullopt;
    }
    return endpoint.last_modified_time();
}

namespace detail {

/// END-4, END-9: invalidate an entire output, or clean up only the gaps
/// left by sampling a collection whose other windows are still live.
// Handover also visits dynamic slots, which survive a capture restart.
enum class WindowReset { All, Withdrawn, Handover };

/// Discard retained samples without publishing a change to the parent.
void clear_windows(const hgraph::TSOutputView& target, WindowReset reset);

/// TIME-3, END-4, END-5: save a growing list's validity before its first write.
void remember_list_value(const hgraph::TSOutputView& list);

/// TIME-3, TIME-7, END-7: the same of a dictionary, before its first write. An
/// empty one is a value, which it loses to a key that comes with none.
void remember_dictionary_value(const hgraph::TSOutputView& dictionary);

/// TIME-3, TIME-7, END-7: keep the validity of any list whose storage
/// survives this clear and may be resized later in the same cycle.
void remember_lists_before_clear(const hgraph::TSOutputView& target);

} // namespace detail

/// `invalidate<T>(input: endpoint<T>)` (END-4): clears the validity,
/// modification, payload and delta of the node's own result, `out`, or of a
/// child of it. A later write of the same evaluation that gives it a value is
/// an error, which `Invalidation` finds. It takes an output's view: an
/// input's value is its producer's to clear.
template <class E>
    requires requires(const E& endpoint) { endpoint.begin_mutation(endpoint.evaluation_time()); }
void fn_invalidate(const E& endpoint) {
    if constexpr (std::is_base_of_v<hgraph::TSBOutputView, E> ||
                  std::is_base_of_v<hgraph::TSLOutputView, E>) {
        detail::remember_lists_before_clear(endpoint.base());
        // END-4, TYPE-11: expiry observers must see empty windows when
        // the SDK invalidates the children and notifies their subscribers.
        detail::clear_windows(endpoint.base(), detail::WindowReset::All);
    }
    static_cast<void>(endpoint.begin_mutation(endpoint.evaluation_time()).invalidate());
}

/// `invalidate(out)` of a set's result (END-4): clears its validity and its
/// members.
template <class K>
void fn_invalidate(const hgraph::Out<hgraph::TSS<K>>& out) {
    static_cast<void>(out.base().begin_mutation(out.evaluation_time()).invalidate());
}

/// `invalidate(out)` of a dictionary's result (END-4): clears its validity
/// and its entries.
template <class K, class V>
void fn_invalidate(const hgraph::Out<hgraph::TSD<K, V>>& out) {
    if constexpr (detail::can_resize<V>) {
        detail::remember_dictionary_value(out.base());
    }
    static_cast<void>(out.base().begin_mutation(out.evaluation_time()).invalidate());
}

namespace detail {

/// How a part of an endpoint of the schema `S` is reached by its position: a
/// struct's field, a tuple's position, or a list's. A form with such parts
/// specializes this with `at(view, index, where, act)`, which calls `act` with
/// the position that `index` names and the part, a `Child`, with
/// `emptied(view)`, for one whose last valid part lost its value, and with
/// `vacant(index, where, act)`, for an endpoint that is not there: `act` is
/// called with the position and a `std::type_identity` of the part's schema.
template <class S>
struct parts {};

template <class S>
concept has_parts = requires { parts<S>::by_position; };

/// Whether `value`, about to be published to `endpoint`, a view or `not_held`,
/// of the schema `S`, gives the part of it at `place` a value (END-4: "a write to
/// an enclosing whole where it supplies that value").
template <class S, class E, class V>
bool supplies(const E& endpoint, const V& value, std::span<const i64> place) {
    if constexpr (has_parts<S>) {
        if (!place.empty()) {
            return gives_value<S>::part(endpoint, value, place);
        }
    }
    return gives_value<S>::of(endpoint, value);
}

/// END-11: the part of `endpoint` at `path` loses its value, and `endpoint` with
/// it where that was its last valid part (END-7). Adds to `place` the positions
/// that `path` names, an index from the end as the position it is.
template <class E>
void invalidate_at(const E& endpoint, std::span<const i64> path, std::vector<i64>& place,
                   std::source_location where);

/// Whether the part of `endpoint` at `place` is valid.
template <class E>
bool valid_at(const E& endpoint, std::span<const i64> place, std::source_location where) {
    if constexpr (has_parts<schema_of<E>>) {
        if (!place.empty()) {
            bool found = false;
            parts<schema_of<E>>::at(endpoint, place.front(), where, [&](i64, const auto& part) {
                found = part.present() && valid_at(part.view(), place.subspan(1), where);
            });
            return found;
        }
    }
    return fn_valid(endpoint);
}

} // namespace detail

/// `invalidate(out.bid)` (END-11): the part of `out`, a node's result, that
/// `path` leads to, a field or a position at each step, loses its value, as one
/// that a delta names in `removed` does (TYPE-16i).
template <class E>
void invalidate_part(const E& out, std::initializer_list<i64> path,
                     std::source_location where = std::source_location::current()) {
    std::vector<i64> place;
    detail::invalidate_at(out, std::span<const i64>{path.begin(), path.size()}, place, where);
}

/// The marks of what an evaluation has invalidated of its node's result (TIME-7,
/// END-4): "No write follows an `invalidate` in one evaluation". Each write of
/// a node that can do both goes through it, and one that would make an
/// invalidated place valid again fails before it publishes, with
/// `value.write_after_invalidate`. It lives in the evaluation alone.
class Invalidation {
  public:
    /// `invalidate(out)` runs.
    void mark() { marked_ = true; }

    /// `invalidate(out.bid)` runs (`invalidate_part`).
    template <class E>
    void part(const E& out, std::initializer_list<i64> path,
              std::source_location where = std::source_location::current()) {
        std::vector<i64> place;
        detail::invalidate_at(out, std::span<const i64>{path.begin(), path.size()}, place, where);
        places_.push_back(std::move(place));
    }

    /// `value`, a value or a delta that is about to be published to `out`, the
    /// result, or the part of it that the positions `At` lead to, which may be
    /// an absent `Child` below a growing list that has not been extended yet.
    /// Fails where it would give an invalidated place a value.
    template <std::size_t... At, class E, class V>
    V&& admit(const E& out, V&& value, std::source_location where = std::source_location::current()) const {
        constexpr std::array<i64, sizeof...(At)> to{static_cast<i64>(At)...};
        admit_at(out, std::span<const i64>{to}, value, where);
        return std::forward<V>(value);
    }

    /// The same of the part that `path` leads to, where only the run gives a
    /// position on it: each step a field or a position counted from the start
    /// (`list_place`).
    template <class E, class V>
    V&& admit(const E& out, std::initializer_list<i64> path, V&& value,
              std::source_location where = std::source_location::current()) const {
        admit_at(out, std::span<const i64>{path.begin(), path.size()}, value, where);
        return std::forward<V>(value);
    }

    /// A designation is about to be given to a `ref` result. Any one counts as
    /// its value, the empty one too (FN-16, END-10).
    void designate(std::source_location where = std::source_location::current()) const {
        if (marked_) {
            refuse(where);
        }
    }

    /// Runs `call`, a native's that takes `out` or a part of it as a `var`
    /// endpoint (FN-15). Only the native knows what it writes, so what it
    /// leaves is looked at once it ends. One that fails passes its own failure on,
    /// and what it gave an invalidated place is cleared all the same (TIME-7,
    /// ERR-8). `out` may be an evaluation that holds its writes, which only one
    /// that is not `const` can clear.
    template <class E, class F>
    decltype(auto) lend(E& out, F&& call,
                        std::source_location where = std::source_location::current()) const {
        // Taken before the call, so that clearing after its failure needs no room.
        std::vector<i64> path = path_room();
        const auto run = [&]() -> decltype(auto) {
            try {
                return std::forward<F>(call)();
            } catch (...) {
                // A failure to clear is dropped: the call's own is passed on.
                std::exception_ptr unclear;
                static_cast<void>(clear_restored(out, path, where, unclear));
                throw;
            }
        };
        if constexpr (std::is_void_v<std::invoke_result_t<F>>) {
            run();
            returned(out, path, where);
        } else {
            decltype(auto) result = run();
            returned(out, path, where);
            return result;
        }
    }

  private:
    /// Fails where `given`, about to be published to the part `out` at `to`,
    /// would give an invalidated place a value.
    template <class E, class V>
    void admit_at(const E& out, std::span<const i64> to, const V& given, std::source_location where) const {
        if constexpr (detail::is_child<E>::value) {
            if (out.present()) {
                admit_as<schema_of<E>>(out.view(), to, given, where);
            } else {
                admit_as<schema_of<E>>(not_held{}, to, given, where);
            }
        } else {
            admit_as<schema_of<E>>(out, to, given, where);
        }
    }

    template <class S, class E, class V>
    void admit_as(const E& out, std::span<const i64> to, const V& given, std::source_location where) const {
        if (marked_ && gives_value<S>::of(out, given)) {
            refuse(where);
        }
        for (const std::vector<i64>& place : places_) {
            const auto shared = std::min(to.size(), place.size());
            if (!std::equal(to.begin(), to.begin() + shared, place.begin())) {
                continue;
            }
            // Written is the place or a part of it, or what holds it.
            if (detail::supplies<S>(out, given, std::span{place}.subspan(shared))) {
                refuse_part(where);
            }
        }
    }

    [[noreturn]] static void refuse(std::source_location where) {
        fail(codes::write_after_invalidate, "`out` is given a value after `invalidate(out)` in the same evaluation",
             where);
    }

    [[noreturn]] static void refuse_part(std::source_location where) {
        fail(codes::write_after_invalidate,
             "a part of `out` is given a value after `invalidate` took it in the same evaluation", where);
    }

    /// What a lent call gave a value after it was invalidated.
    enum class Restored { Nothing, Whole, Part };

    /// An empty path with room for the longest of `places_`.
    [[nodiscard]] std::vector<i64> path_room() const {
        std::size_t longest = 0;
        for (const std::vector<i64>& place : places_) {
            longest = std::max(longest, place.size());
        }
        std::vector<i64> path;
        path.reserve(longest);
        return path;
    }

    /// A lent call returned: fails where it gave an invalidated place a value.
    template <class E>
    void returned(E& out, std::vector<i64>& path, std::source_location where) const {
        std::exception_ptr unclear;
        const Restored restored = clear_restored(out, path, where, unclear);
        if (unclear) {
            std::rethrow_exception(unclear);
        }
        if (restored == Restored::Whole) {
            refuse(where);
        }
        if (restored == Restored::Part) {
            refuse_part(where);
        }
    }

    /// Clears every invalidated place of `out` that has a value again, and says
    /// whether it cleared one. A failure to clear one keeps none of the others from
    /// being cleared, and the first is left in `unclear`. `path` is room to write a
    /// place's positions in.
    template <class E>
    [[nodiscard]] Restored clear_restored(E& out, std::vector<i64>& path, std::source_location where,
                                          std::exception_ptr& unclear) const {
        const auto attempt = [&unclear](const auto& clear) {
            try {
                clear();
            } catch (...) {
                if (!unclear) {
                    unclear = std::current_exception();
                }
            }
        };
        Restored restored = Restored::Nothing;
        if (marked_) {
            attempt([&] {
                if (fn_valid(out)) {
                    fn_invalidate(out);
                    restored = Restored::Whole;
                }
            });
            if (restored == Restored::Whole) {
                return restored;
            }
        }
        // END-11: only a form with parts has one invalidated alone.
        if constexpr (detail::has_parts<schema_of<E>>) {
            for (const std::vector<i64>& place : places_) {
                attempt([&] {
                    if (detail::valid_at(out, place, where)) {
                        path.clear();
                        detail::invalidate_at(out, place, path, where);
                        restored = Restored::Part;
                    }
                });
            }
        }
        return restored;
    }

    bool marked_{};
    /// The parts of the result that were invalidated alone.
    std::vector<std::vector<i64>> places_{};
};

namespace detail {

/// Give `handlers` the evaluation, then `commit` what it holds. A failure is
/// passed on once what came before it is committed (ERR-8).
template <class E, class F, class C>
void run_and_commit(E& evaluation, F& handlers, const C& commit) {
    try {
        handlers(evaluation);
    } catch (...) {
        commit();
        throw;
    }
    commit();
}

} // namespace detail

/// TIME-7, END-4, END-5: a result published whole has just one place.
/// The outer optional records a write, including a published null (TYPE-15).
template <class O>
class WholeEvaluation {
  public:
    using schema = schema_of<O>;
    using Value = schema_value_t<schema>;
    using Delta = typename endpoint_read<schema>::delta_type;

    explicit WholeEvaluation(const O& output) : output_(output) {}

    /// TIME-9, TIME-1: reads see earlier actions in this evaluation.
    bool valid() const { return held_.has_value() || (!cleared_ && fn_valid(output_)); }

    std::optional<Value> staged_whole() const {
        return held_ || cleared_ ? held_ : whole<schema>::read(output_);
    }

    void invalidate() {
        held_.reset();
        cleared_ = true;
    }

    /// Use the same publication dispatch as a staged dictionary entry.
    struct staged_publisher {
        static void whole(WholeEvaluation& out, const Value& value, std::source_location where) {
            if (out.cleared_) {
                Invalidation mark;
                mark.mark();
                mark.admit(out, value, where);
            }
            out.held_.emplace(value);
        }

        static void change(WholeEvaluation& out, const Delta& delta, std::source_location where) {
            // TYPE-16: only a nullable has a distinct delta. A composite
            // payload applies that delta to the value staged so far.
            if constexpr (std::is_same_v<Value, Delta>) {
                whole(out, delta, where);
            } else if constexpr (std::is_same_v<Value, decltype(delta.value)>) {
                whole(out, delta.value, where);
            } else {
                publisher<schema>::change(out, delta, where);
            }
        }
    };

    /// ERR-8: settle the declared result and any contextual projection
    /// together, including when a later expression failed.
    template <class F, class P>
    void run(F&& handlers, P&& project) {
        detail::run_and_commit(*this, handlers, [&] {
            if (held_) {
                hglrt::publish(output_, *held_);
                project(held_);
            } else if (cleared_ && fn_valid(output_)) {
                fn_invalidate(output_);
                project(held_);
            }
        });
    }

    template <class F>
    void run(F&& handlers) {
        run(handlers, [](const auto&) {});
    }

  private:
    const O& output_;
    std::optional<Value> held_;
    bool cleared_{};
};

/// END-4: discard this evaluation's writes and mark the result cleared.
template <class O>
void fn_invalidate(WholeEvaluation<O>& out) {
    out.invalidate();
}

/// `is_active<T>(input: endpoint<T>) -> bool` (END-5, TIME-9): the current
/// activity of the node's direct input, whether a publication of it wakes
/// the node, read while it is not valid too.
template <class E>
    requires requires(const E& input) { input.active(); }
bool fn_is_active(const E& input) {
    return input.active();
}

/// The same of an input that an anonymous function captures (FN-14).
template <class V>
bool fn_is_active(const Child<V>& input) {
    return input.present() && input.view().active();
}

/// `is_active` of the node's direct input in `stop` (TIME-5: "Every input
/// is passive in `stop`"). hgraph passivates a node's inputs only after its
/// stop callback returns, so the binding's own flag still says what it was
/// in the last evaluation; the hook reads the language's answer instead.
template <class E>
    requires requires(const E& input) { input.active(); }
bool fn_is_active_in_stop(const E&) {
    return false;
}

/// `activate<T>(input: endpoint<T>)` (END-5, TIME-9): makes the node's
/// direct input active, so that each publication of it wakes the node.
template <class E>
    requires requires(E& input) { input.make_active(); }
void fn_activate(E& input) {
    input.make_active();
}

/// The same of an input that an anonymous function captures (FN-14).
template <class V>
void fn_activate(const Child<V>& input) {
    if (input.present()) {
        V{input.view().base().borrowed_ref()}.make_active();
    }
}

/// `passivate<T>(input: endpoint<T>)` (END-5, TIME-3: "Passivating an input
/// removes it as a wake source"): makes the node's direct input passive. It
/// is read as it was: "Active and passive inputs read the same validity,
/// payload and delta".
template <class E>
    requires requires(E& input) { input.make_passive(); }
void fn_passivate(E& input) {
    input.make_passive();
}

/// The same of an input that an anonymous function captures (FN-14).
template <class V>
void fn_passivate(const Child<V>& input) {
    if (input.present()) {
        V{input.view().base().borrowed_ref()}.make_passive();
    }
}

} // namespace hglrt
