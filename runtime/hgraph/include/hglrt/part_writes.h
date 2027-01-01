// What one evaluation holds of a struct, a tuple, a fixed list or a nullable with
// parts (TIME-7, END-5): the writes of each part, over what the output held as the
// evaluation began. Included by keyed.h, whose `KeyedWrites` a part that is a set or
// a dictionary keeps, and which holds an entry with parts by what is here.
//
// A handler writes `out` and its parts as it writes hgraph's outputs: `StagedPart`
// has the parts that the output has, so the publishers of structs.h and
// list_endpoints.h write to it, and the reads of both read from it. When the
// handlers have ended, or one has failed (ERR-8), `publish_to` gives hgraph each
// part that was set once, and then invalidates each that was lost once. A part that
// had no value and is written and cleared reaches hgraph in no form.
//
// A result with a growing list or a window in it, and a `ref` result, are not held
// (`can_stage`): each write of them is hgraph's at once (#2026, A4). The design is in
// docs/design/delta-builder.md.
#pragma once

#include <hglrt/endpoints.h>
#include <hglrt/list_endpoints.h>
#include <hglrt/structs.h>

#include <hgraph/types/generated.h>

#include <cstddef>
#include <optional>
#include <source_location>
#include <tuple>
#include <type_traits>
#include <utility>
#include <vector>

namespace hglrt {

namespace keyed_detail {
/// The writes that an evaluation holds of an endpoint of the form `S` (keyed.h).
template <class S>
struct KeyedWrites;
} // namespace keyed_detail

namespace detail {

/// Whether an evaluation can hold its writes of the form `S`.
template <class S>
inline constexpr bool can_stage = false;
template <class T>
inline constexpr bool can_stage<hgraph::TS<T>> = true;
template <class K>
inline constexpr bool can_stage<hgraph::TSS<K>> = true;
template <class K, class V>
inline constexpr bool can_stage<hgraph::TSD<K, V>> = can_stage<V>;
template <class C, auto N>
inline constexpr bool can_stage<hgraph::TSL<C, N>> = !list_schema<hgraph::TSL<C, N>>::growing && can_stage<C>;
template <class T, class... F>
inline constexpr bool can_stage<hgraph::NominalTSB<T, F...>> = (can_stage<typename F::schema> && ...);
template <class... F>
inline constexpr bool can_stage<hgraph::UnNamedTSB<F...>> = (can_stage<typename F::schema> && ...);

/// The form of a struct or a tuple, or of a nullable with parts: its parts are
/// fields, a nullable's its null mark and its V.
template <class S>
concept with_fields = bundle<S> || null_or_schema<S>::value;

/// A form with parts whose writes an evaluation holds part by part.
template <class S>
concept staged_parts = (with_fields<S> || list_schema<S>::value) && can_stage<S>;

/// Whether `S` is such a form, or a dictionary with one in its entries at any depth.
template <class S>
inline constexpr bool parts_within = staged_parts<S>;
template <class K, class V>
inline constexpr bool parts_within<hgraph::TSD<K, V>> = parts_within<V>;

/// How many parts the form `S` has.
template <class S>
inline constexpr std::size_t part_total = [] {
    if constexpr (with_fields<S>) {
        return std::tuple_size_v<typename bundle_schema<S>::fields>;
    } else {
        return list_schema<S>::size;
    }
}();

/// What the evaluation has done to an endpoint that is written as one, and whether
/// that was valid before it did. The first action records the second: it is the
/// validity that the net change is taken against (TYPE-16i), and no later one moves it.
struct PartState {
    enum class Action { None, Written, Cleared };

    Action action{Action::None};
    bool touched{};
    bool held{};

    void touch(bool valid) {
        if (!touched) {
            touched = true;
            held = valid;
        }
    }

    void clear(bool valid) {
        touch(valid);
        action = Action::Cleared;
    }

    void write(bool valid) {
        touch(valid);
        action = Action::Written;
    }

    /// Whether it has lost the value that hgraph holds.
    [[nodiscard]] bool lost() const { return action == Action::Cleared && held; }
};

/// `data` again, or none.
inline hgraph::TSDataView same_data(const hgraph::TSDataView& data) {
    if (data.valid()) {
        return data.borrowed_ref();
    }
    return {};
}

/// The writes of a part with one endpoint or with keys: a scalar, an atomic, a set or
/// a dictionary.
template <class S>
struct LeafWrites {
    using Writes = keyed_detail::KeyedWrites<S>;
    static constexpr bool keeps_keys = Writes::keeps_keys;

    /// `value` takes the place of what the part holds. `original` is the part's data
    /// as the evaluation began, or none.
    template <class V>
    void replace(const hgraph::TSDataView& original, const V& value, std::source_location where) {
        const auto base = held_data(original);
        state.touch(base.valid());
        writes.replace(base, value, where);
        state.write(base.valid());
    }

    /// `delta` is added to what the part holds.
    template <class D>
    void record(const hgraph::TSDataView& original, const D& delta, std::source_location where) {
        const auto base = resume(original);
        writes.record(base, delta, where);
        state.write(base.valid());
    }

    /// The entry of `key` of a dictionary is written by `change`.
    template <class K, class F>
    void edit(const hgraph::TSDataView& original, const K& key, F&& change) {
        const auto base = resume(original);
        writes.edit(base, key, std::forward<F>(change));
        state.write(base.valid());
    }

    void clear(bool valid) {
        state.clear(valid);
        writes = Writes{};
    }

    /// `KeyedWrites::replace`: a key that `before` had and that is here still stays
    /// the one held (TYPE-25.4).
    void keep_keys(const LeafWrites& before) {
        if (state.action == PartState::Action::Written && before.state.action == PartState::Action::Written) {
            writes.keep_keys(before.writes);
        }
    }

    /// Whether the part is given a value that changes it or makes it valid.
    [[nodiscard]] bool updates() const {
        return state.action == PartState::Action::Written && (!state.held || writes.has_change());
    }
    [[nodiscard]] bool losses() const { return state.lost(); }

    Writes writes{};
    PartState state{};

  private:
    static hgraph::TSDataView held_data(const hgraph::TSDataView& original) {
        if (original.valid() && original.has_current_value()) {
            return original.borrowed_ref();
        }
        return {};
    }

    /// A change of a part that was cleared starts from nothing: what it held then is
    /// lost where the change does not give it again.
    hgraph::TSDataView resume(const hgraph::TSDataView& original) {
        auto base = held_data(original);
        state.touch(base.valid());
        if (state.action == PartState::Action::Cleared) {
            writes.withdraw(base);
        }
        return base;
    }
};

/// The record of a part of the form `S`.
template <class S>
struct part_writes {
    using type = LeafWrites<S>;
};
template <staged_parts S>
struct part_writes<S> {
    using type = keyed_detail::KeyedWrites<S>;
};
template <class S>
using part_writes_t = typename part_writes<S>::type;

template <class Fields>
struct field_writes;
template <class... F>
struct field_writes<std::tuple<F...>> {
    using type = std::tuple<part_writes_t<typename F::schema>...>;
};

/// The records of the parts of the form `S`. A list's are made when one is first
/// asked for.
template <class S>
struct part_records {
    using type = std::vector<part_writes_t<typename list_schema<S>::element>>;
};
template <with_fields S>
struct part_records<S> {
    using type = typename field_writes<typename bundle_schema<S>::fields>::type;
};

/// Whether a part of these records has keys that can be equal and differ
/// (`KeyedWrites::keeps_keys`).
template <class Records>
inline constexpr bool records_keep_keys = false;
template <class... W>
inline constexpr bool records_keep_keys<std::tuple<W...>> = (W::keeps_keys || ...);
template <class W>
inline constexpr bool records_keep_keys<std::vector<W>> = W::keeps_keys;

/// The data of the part `index` of `whole`, or none.
inline hgraph::TSDataView part_data(const hgraph::TSDataView& whole, std::size_t index) {
    if (whole.valid() && index < whole.indexed_child_count()) {
        return whole.indexed_child_at(index);
    }
    return {};
}

/// What an endpoint of the form `S` held as the evaluation began, where only its data
/// is at hand, as of a dictionary's entry, or none. It says what is valid, which is
/// all that a write asks.
template <class S>
struct DataPart {
    using schema = S;

    DataPart() = default;
    explicit DataPart(hgraph::TSDataView of) : data(std::move(of)) {}
    DataPart(const DataPart& other) : data(same_data(other.data)) {}
    DataPart(DataPart&&) = default;
    DataPart& operator=(const DataPart&) = delete;
    DataPart& operator=(DataPart&&) = delete;
    ~DataPart() = default;

    [[nodiscard]] bool staged_valid() const { return holds_entry_value(data); }
    [[nodiscard]] bool valid() const { return staged_valid(); }

    template <std::size_t I>
    auto own_child() const {
        return DataPart<typename field_of<I, S>::schema>{part_data(data, I)};
    }
    auto operator[](std::size_t index) const
        requires list_schema<S>::value
    {
        return DataPart<typename list_schema<S>::element>{part_data(data, index)};
    }

    hgraph::TSDataView data{};
};

/// The data of the endpoint `endpoint`, which is valid: a `DataPart`, a view of
/// hgraph's or a `Child`.
template <class E>
hgraph::TSDataView data_of(const E& endpoint) {
    const auto& view = viewed(endpoint);
    if constexpr (requires { view.data; }) {
        return same_data(view.data);
    } else if constexpr (requires { view.base().data_view(); }) {
        return view.base().data_view().borrowed_ref();
    } else {
        return view.data_view().borrowed_ref();
    }
}

/// TIME-1, TIME-7: the whole value that `writes` make of `began`, the endpoint as
/// the evaluation began, which has no parts: a dictionary of entries with parts read
/// entry by entry, a set's or another dictionary's changes over what it held, or the
/// last value written. Nothing where it cannot be read whole. Asked only where there
/// is a write.
template <class S, class E>
std::optional<schema_value_t<S>> whole_after(const keyed_detail::KeyedWrites<S>& writes, const E& began) {
    using Value = schema_value_t<S>;
    if constexpr (parts_within<S>) {
        return read_over(writes, began);
    } else if constexpr (requires(Value& now) { writes.apply(now); }) {
        std::optional<Value> now{std::in_place};
        if (fn_valid(began)) {
            now = read_whole(began);
        }
        if (now.has_value()) {
            writes.apply(*now);
        }
        return now;
    } else {
        return std::optional<Value>{std::in_place, writes.value()};
    }
}

/// The position `index` of the fixed list `values`, a view, a `Child` or a `DataPart`.
template <class E>
auto position_of(const E& values, std::size_t index) {
    if constexpr (is_child<E>::value) {
        using V = std::remove_cvref_t<decltype(values.view()[index])>;
        return values.present() ? Child<V>{values.view()[index]} : Child<V>{};
    } else {
        return values[index];
    }
}

} // namespace detail

/// `out`, or a part of it, in an evaluation that holds its writes (TIME-7): `writes`,
/// what the evaluation has made of it so far, or null where that is nothing, over
/// `original`, the endpoint as the evaluation began. It is written and read as
/// hgraph's view of the part is. `E` is a view, a reference to one, a `Child` or a
/// `DataPart`, and `W` the record of the form, `const` where it is only read.
template <class E, class W>
class StagedPart {
  public:
    using schema = schema_of<E>;
    using staged_place = void;
    using Value = schema_value_t<schema>;

    /// `gone`: the evaluation has taken what `original` holds, with the entry or the
    /// dictionary that it is in, and has written nothing of it since.
    StagedPart(W* writes, E original, bool entry = false, bool gone = false)
        : writes_(writes), original_(std::forward<E>(original)), entry_(entry), gone_(gone) {}

    /// END-7, TIME-9: whether it is valid after the actions so far. What has parts is
    /// where a part is.
    [[nodiscard]] bool staged_valid() const {
        if (writes_ == nullptr) {
            return !gone_ && fn_valid(original_);
        }
        if constexpr (!detail::staged_parts<schema>) {
            return valid_after(writes_->state);
        } else if constexpr (detail::part_total<schema> == 0) {
            return valid_after(writes_->whole);
        } else {
            return any_part([](const auto& part) { return fn_valid(part); });
        }
    }
    [[nodiscard]] bool valid() const { return staged_valid(); }

    /// What `detail::parts` asks of a list's position: it is always there.
    [[nodiscard]] bool present() const noexcept { return true; }
    [[nodiscard]] const StagedPart& view() const noexcept { return *this; }

    /// Whether it is a dictionary's own entry, which is never null for want of a
    /// value (TIME-1).
    [[nodiscard]] bool is_entry() const noexcept { return entry_; }

    /// The endpoint as the evaluation began, also once it is `gone`: it says when
    /// it was last published (TIME-9).
    [[nodiscard]] const std::remove_reference_t<E>& original() const noexcept { return original_; }

    /// The field or the position `I`.
    template <std::size_t I>
    auto own_child() const
        requires detail::with_fields<schema>
    {
        auto began = child<I>(original_);
        using Part = std::remove_pointer_t<decltype(writes_->template field<I>())>;
        return StagedPart<decltype(began), Part>{writes_ == nullptr ? nullptr : writes_->template field<I>(),
                                                    std::move(began), false, writes_ == nullptr && gone_};
    }

    /// The position `index` of a list.
    auto operator[](std::size_t index) const
        requires detail::list_schema<schema>::value
    {
        auto began = detail::position_of(original_, index);
        using Part = std::remove_pointer_t<decltype(writes_->position(index))>;
        return StagedPart<decltype(began), Part>{writes_ == nullptr ? nullptr : writes_->position(index),
                                                    std::move(began), false, writes_ == nullptr && gone_};
    }
    [[nodiscard]] std::size_t size() const
        requires detail::list_schema<schema>::value
    {
        return detail::list_schema<schema>::size;
    }

    /// TIME-1: the value now of a part that has no parts, or nothing where it is not
    /// valid. One with parts is read through them (`whole`).
    std::optional<Value> staged_whole() const
        requires(!detail::staged_parts<schema>)
    {
        if (cleared()) {
            return std::nullopt;
        }
        if (writes_ == nullptr || writes_->state.action == Action::None) {
            return detail::read_whole(original_);
        }
        return detail::whole_after(writes_->writes, original_);
    }

    /// TIME-9: whether every entry of a dictionary is valid.
    [[nodiscard]] bool staged_all_valid() const
        requires detail::is_dict<Value>::value
    {
        if (cleared()) {
            return false;
        }
        if (writes_ == nullptr || writes_->state.action == Action::None) {
            return fn_all_valid(original_);
        }
        return every_entry_valid(writes_->writes, original_);
    }

    /// Whether the evaluation has cleared it, and has not written it since.
    [[nodiscard]] bool cleared() const
        requires(!detail::staged_parts<schema>)
    {
        return writes_ == nullptr ? gone_ : writes_->state.action == Action::Cleared;
    }

    /// What the evaluation has written of a set or a dictionary, or null.
    [[nodiscard]] auto keyed_writes() const -> const keyed_detail::KeyedWrites<schema>*
        requires(!detail::staged_parts<schema>)
    {
        return writes_ != nullptr && writes_->state.action == Action::Written ? &writes_->writes : nullptr;
    }

    /// `value` takes the place of what a part with no parts holds.
    void replace(const Value& value, std::source_location where) const
        requires(!detail::staged_parts<schema>)
    {
        writes_->state.touch(fn_valid(original_));
        writes_->replace(data(), value, where);
    }

    /// `delta` is added to what such a part holds.
    template <class D>
    void record(const D& delta, std::source_location where) const
        requires(!detail::staged_parts<schema>)
    {
        writes_->state.touch(fn_valid(original_));
        writes_->record(data(), delta, where);
    }

    /// The write that hgraph's view of a scalar has, which sets a null's mark.
    void set(const Value& value) const
        requires(!detail::staged_parts<schema>)
    {
        replace(value, std::source_location::current());
    }

    /// Gives `change` the record, and the data as the evaluation began.
    template <class F>
    void edit(F&& change, std::source_location) const {
        change(*writes_, data());
    }

    /// What has no part is given its one value.
    void hold_empty() const
        requires detail::staged_parts<schema>
    {
        writes_->whole.write(fn_valid(original_));
    }

    /// END-4, END-11: it loses its value, and every part of it.
    void invalidate() const {
        if constexpr (!detail::staged_parts<schema>) {
            writes_->clear(fn_valid(original_));
        } else if constexpr (detail::part_total<schema> == 0) {
            writes_->whole.clear(fn_valid(original_));
        } else {
            static_cast<void>(any_part([](const auto& part) {
                part.invalidate();
                return false;
            }));
        }
    }

    /// The same place over the data alone, which can be copied.
    auto writer() const { return StagedPart<detail::DataPart<schema>, W>{writes_, detail::DataPart<schema>{data()}}; }

  private:
    using Action = detail::PartState::Action;

    [[nodiscard]] bool valid_after(const detail::PartState& state) const {
        return state.action == Action::Written || (state.action == Action::None && fn_valid(original_));
    }

    /// Whether `ask` is true of a part, asked in order up to that one.
    template <class F>
    bool any_part(F&& ask) const {
        if constexpr (detail::with_fields<schema>) {
            return [&]<std::size_t... I>(std::index_sequence<I...>) {
                return (ask(own_child<I>()) || ...);
            }(std::make_index_sequence<detail::part_total<schema>>{});
        } else {
            for (std::size_t index = 0; index < size(); ++index) {
                if (ask((*this)[index])) {
                    return true;
                }
            }
            return false;
        }
    }

    [[nodiscard]] hgraph::TSDataView data() const {
        if (fn_valid(original_)) {
            return detail::data_of(original_);
        }
        return {};
    }

    W* writes_;
    E original_;
    bool entry_;
    bool gone_;
};

/// END-4: `invalidate` of what an evaluation holds.
template <class E, class W>
void fn_invalidate(const StagedPart<E, W>& place) {
    place.invalidate();
}

/// TIME-9, END-6: the node's own writes do not move it within the evaluation.
template <class E, class W>
std::optional<datetime> fn_last_modified(const StagedPart<E, W>& place) {
    return fn_last_modified(place.original());
}

namespace detail {

/// How `publish` writes a part that has no parts: into the evaluation.
struct StagedLeaf {
    template <class P>
    static void whole(const P& out, const typename P::Value& value, std::source_location where) {
        out.replace(value, where);
    }
    template <class P>
    static void change(const P& out, const typename endpoint_read<schema_of<P>>::delta_type& delta,
                       std::source_location where) {
        out.record(delta, where);
    }
};

/// One with parts has its form's own publisher, which writes to each of them.
template <class E, class W, class S>
    requires(!staged_parts<S>)
struct publisher_of<StagedPart<E, W>, S> {
    using type = StagedLeaf;
};

// ---- A part of a dictionary's entry, as a place to write --------------------

template <class S, class Parent, class Step>
class EntryPart;

/// The step from what is held of an entry to its field `I`, or to its position.
template <std::size_t I>
struct FieldStep {
    template <class W, class F>
    void operator()(W& writes, const hgraph::TSDataView& held, F&& change) const {
        change(*writes.template field<I>(), part_data(held, I));
    }
};
struct PositionStep {
    std::size_t index;

    template <class W, class F>
    void operator()(W& writes, const hgraph::TSDataView& held, F&& change) const {
        change(*writes.position(index), part_data(held, index));
    }
};

/// The parts of a place `Place` of the form `S` that is an entry or below one. The
/// key is added by the write and not by making the place, so a part is the way to it
/// (`edit`) and not what it is.
template <class Place, class S>
class PlaceParts {
  public:
    using staged_place = void;

    template <std::size_t I>
    auto own_child() const
        requires with_fields<S>
    {
        return EntryPart<typename field_of<I, S>::schema, Place, FieldStep<I>>{self(), {}};
    }
    auto operator[](std::size_t index) const
        requires list_schema<S>::value
    {
        return EntryPart<typename list_schema<S>::element, Place, PositionStep>{self(), {index}};
    }
    [[nodiscard]] std::size_t size() const
        requires list_schema<S>::value
    {
        return list_schema<S>::size;
    }

    /// Gives `act` the place as a `StagedPart`, whose writes the entry then has.
    template <class F>
    void within(F&& act, std::source_location where = std::source_location::current()) const
        requires staged_parts<S>
    {
        place_within(act, where);
    }

  protected:
    template <class F>
    void place_within(F& act, std::source_location where) const {
        self().edit(
            [&act](auto& writes, const hgraph::TSDataView& held) {
                using W = std::remove_reference_t<decltype(writes)>;
                act(StagedPart<DataPart<S>, W>{&writes, DataPart<S>{same_data(held)}});
            },
            where);
    }

  private:
    const Place& self() const { return static_cast<const Place&>(*this); }
};

/// `out[key].bid`, or a part further down, as the place that an assignment writes
/// (TIME-7, GEN-20).
template <class S, class Parent, class Step>
class EntryPart : public PlaceParts<EntryPart<S, Parent, Step>, S> {
  public:
    using schema = S;

    /// How `publish` writes to the place: into the evaluation.
    struct staged_publisher {
        template <class V>
        static void whole(const EntryPart& out, const V& value, std::source_location where) {
            out.publish(value, where);
        }
        template <class D>
        static void change(const EntryPart& out, const D& delta, std::source_location where) {
            out.publish(delta, where);
        }
    };

    EntryPart(Parent parent, Step step) : parent_(std::move(parent)), step_(step) {}

    /// Gives `change` the record of this part, and its data as the evaluation began.
    template <class F>
    void edit(F&& change, std::source_location where) const {
        parent_.edit([&](auto& writes, const hgraph::TSDataView& held) { step_(writes, held, change); }, where);
    }

  private:
    template <class V>
    void publish(const V& value, std::source_location where) const {
        auto act = [&](const auto& part) { hglrt::publish(part, value, where); };
        this->place_within(act, where);
    }

    Parent parent_;
    Step step_;
};

// ---- The end of the evaluation ---------------------------------------------

/// Gives `out`, hgraph's, each part that `writes` sets, once. Asked where there is one.
template <class S, class O>
void give_updates(const LeafWrites<S>& writes, const O& out) {
    writes.writes.publish_to(out);
}
template <class S, class O>
void give_updates(const keyed_detail::KeyedWrites<S>& writes, const O& out) {
    if constexpr (part_total<S> == 0) {
        give_empty(out);
    } else if constexpr (with_fields<S>) {
        const auto give = [](const auto& part, const auto& to) {
            if (part.updates()) {
                give_updates(part, to());
            }
        };
        [&]<std::size_t... I>(std::index_sequence<I...>) {
            (give(*writes.template field<I>(), [&out] { return child<I>(out); }), ...);
        }(std::make_index_sequence<part_total<S>>{});
    } else {
        for (std::size_t index = 0; index < writes.parts.size(); ++index) {
            if (writes.parts[index].updates()) {
                give_updates(writes.parts[index], written_position(out, index));
            }
        }
    }
}

/// Whether nothing is left of `out` once `writes`, whose updates it has, take what
/// they lose (END-7).
template <class W, class O>
bool all_lost(const W& writes, const O& out) {
    return !StagedPart<const O&, const W>{&writes, out}.staged_valid();
}

/// Invalidates each part of `out` that `writes` lose, once (TYPE-16i): what has no
/// valid part left is invalidated whole, in the place of its parts (END-4). Asked
/// where there is a loss.
template <class S, class O>
void give_losses(const LeafWrites<S>&, const O& out) {
    if (fn_valid(out)) {
        invalidated(out);
    }
}
template <class S, class O>
void give_losses(const keyed_detail::KeyedWrites<S>& writes, const O& out) {
    if (all_lost(writes, out)) {
        if (fn_valid(out)) {
            invalidated(out);
        }
    } else if constexpr (part_total<S> != 0 && with_fields<S>) {
        const auto give = [](const auto& part, const auto& to) {
            if (part.losses()) {
                give_losses(part, to());
            }
        };
        [&]<std::size_t... I>(std::index_sequence<I...>) {
            (give(*writes.template field<I>(), [&out] { return child<I>(out); }), ...);
        }(std::make_index_sequence<part_total<S>>{});
    } else if constexpr (part_total<S> != 0) {
        for (std::size_t index = 0; index < writes.parts.size(); ++index) {
            const auto& part = writes.parts[index];
            if (!part.losses()) {
                continue;
            }
            const auto to = out[index];
            if constexpr (tracked_position<typename list_schema<S>::element>) {
                // END-5: the list keeps what the position held for its readers.
                if (!all_lost(part, to)) {
                    writing_position(out.base(), index, PositionWrite::Invalidate);
                } else if (fn_valid(to) && removing_position(out.base(), index)) {
                    continue;
                }
            }
            give_losses(part, to);
        }
    }
}

} // namespace detail

namespace keyed_detail {

/// What an evaluation holds of a struct, a tuple, a fixed list or a nullable with
/// parts: the record of each part (TIME-7). Nothing is held of the whole but where it
/// has no part.
template <class S>
    requires detail::staged_parts<S>
struct KeyedWrites<S> {
    static constexpr bool keeps_keys = detail::records_keep_keys<typename detail::part_records<S>::type>;

    /// Adds the change `delta` to what is held, over `original`, the data as the
    /// evaluation began, or none.
    template <class D>
    void record(const hgraph::TSDataView& original, const D& delta,
                std::source_location where = std::source_location::current()) {
        hglrt::publish(place(original), delta, where);
    }

    /// `value`, given whole, takes the place of every part.
    template <class V>
    void replace(const hgraph::TSDataView& original, const V& value, std::source_location where) {
        if constexpr (keeps_keys) {
            // A copy: what a part held as the evaluation began stays recorded.
            const KeyedWrites before = *this;
            withdraw(original);
            hglrt::publish(place(original), value, where);
            keep_keys(before);
        } else {
            withdraw(original);
            hglrt::publish(place(original), value, where);
        }
    }

    /// `replace`: the same of the keys in each part.
    void keep_keys(const KeyedWrites& before) {
        const auto keep = [](auto& part, const auto& earlier) {
            if constexpr (std::remove_cvref_t<decltype(part)>::keeps_keys) {
                part.keep_keys(earlier);
            }
        };
        if constexpr (detail::with_fields<S>) {
            [&]<std::size_t... I>(std::index_sequence<I...>) {
                (keep(std::get<I>(parts), std::get<I>(before.parts)), ...);
            }(std::make_index_sequence<detail::part_total<S>>{});
        } else if (!before.parts.empty()) {
            for (std::size_t index = 0; index < parts.size(); ++index) {
                keep(parts[index], before.parts[index]);
            }
        }
    }

    void withdraw(const hgraph::TSDataView& original) { place(original).invalidate(); }

    template <std::size_t I>
    auto* field() {
        return &std::get<I>(parts);
    }
    template <std::size_t I>
    const auto* field() const {
        return &std::get<I>(parts);
    }

    auto* position(std::size_t index) {
        if (parts.empty()) {
            parts.resize(detail::part_total<S>);
        }
        return &parts[index];
    }
    const auto* position(std::size_t index) const { return parts.empty() ? nullptr : &parts[index]; }

    /// Whether a part is set, and whether one that was valid is lost.
    [[nodiscard]] bool updates() const {
        if constexpr (detail::part_total<S> == 0) {
            return whole.action == detail::PartState::Action::Written && !whole.held;
        } else {
            return any([](const auto& part) { return part.updates(); });
        }
    }
    [[nodiscard]] bool losses() const {
        if constexpr (detail::part_total<S> == 0) {
            return whole.lost();
        } else {
            return any([](const auto& part) { return part.losses(); });
        }
    }
    [[nodiscard]] bool has_change() const { return updates() || losses(); }

    /// The one write of hgraph's `out`. What is set comes first, so that what keeps a
    /// valid part stays valid throughout (TYPE-16i).
    template <class O>
    void publish_to(const O& out) const {
        if (updates()) {
            detail::give_updates(*this, out);
        }
        if (losses()) {
            detail::give_losses(*this, out);
        }
    }

    typename detail::part_records<S>::type parts{};
    /// Of a form with no part.
    detail::PartState whole{};

  private:
    auto place(const hgraph::TSDataView& original) {
        return StagedPart<detail::DataPart<S>, KeyedWrites>{this, detail::DataPart<S>{detail::same_data(original)}};
    }

    template <class F>
    bool any(const F& ask) const {
        if constexpr (detail::with_fields<S>) {
            return std::apply([&](const auto&... part) { return (ask(part) || ...); }, parts);
        } else {
            for (const auto& part : parts) {
                if (ask(part)) {
                    return true;
                }
            }
            return false;
        }
    }
};

} // namespace keyed_detail

/// The one write of a result with parts that its evaluation can write more than once
/// (TIME-7, END-5): a struct, a tuple, a fixed list, or a nullable with parts. The
/// handlers write and read the place that `run` gives them in the stead of `out`.
template <class O>
class PartsEvaluation {
  public:
    explicit PartsEvaluation(const O& output) : output_(output), place_(&writes_, output) {}
    PartsEvaluation(const PartsEvaluation&) = delete;
    PartsEvaluation& operator=(const PartsEvaluation&) = delete;

    /// An early return leaves the handlers, and a failure is passed on once the writes
    /// before it are published (ERR-8).
    template <class F>
    void run(F&& handlers) {
        detail::run_and_commit(place_, handlers, [this] { writes_.publish_to(output_); });
    }

  private:
    using Writes = keyed_detail::KeyedWrites<schema_of<O>>;

    const O& output_;
    Writes writes_{};
    StagedPart<const O&, Writes> place_;
};

} // namespace hglrt
