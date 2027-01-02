// What one evaluation holds of a struct, a tuple, a list, a window or a nullable with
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
// A list that grows also has the length that the writes so far give it, which is given
// to hgraph once, also where the list ends with no value (TYPE-16e). A window holds the
// last value that arrives (TYPE-11), and starts again where the evaluation dropped it.
// The design is in docs/design/delta-builder.md.
#pragma once

#include <hglrt/endpoints.h>
#include <hglrt/list_endpoints.h>
#include <hglrt/structs.h>
#include <hglrt/windows.h>

#include <hgraph/types/generated.h>

#include <algorithm>
#include <chrono>
#include <cstddef>
#include <cstdint>
#include <map>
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
inline constexpr bool can_stage<hgraph::TSL<C, N>> = can_stage<C>;
template <class V, std::size_t Max, std::size_t Min>
inline constexpr bool can_stage<hgraph::TSW<V, Max, Min>> = true;
template <class V, std::int64_t Max, std::int64_t Min>
inline constexpr bool can_stage<hgraph::TSWDuration<V, Max, Min>> = true;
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

/// The form of a list that grows, whose length an evaluation holds too.
template <class S>
concept growing_list = list_schema<S>::value && list_schema<S>::growing;

/// Whether `S` is a form with parts or a window's, which starts again where its entry
/// does, or a dictionary with one in its entries at any depth.
template <class S>
inline constexpr bool parts_within = staged_parts<S> || is_window<S>::value;
template <class K, class V>
inline constexpr bool parts_within<hgraph::TSD<K, V>> = parts_within<V>;

/// How many parts the form `S` has, which is no list that grows.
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

/// The records of the parts of the form `S`. A fixed list's are made when one is first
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
    /// The positions of a list, which one with no value can have too (TYPE-16).
    [[nodiscard]] std::size_t size() const { return data.valid() ? data.indexed_child_count() : 0; }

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

/// The same of one that may not be there, or none. It may have no value.
template <class E>
hgraph::TSDataView data_if_present(const E& endpoint) {
    if (present(endpoint)) {
        return data_of(endpoint);
    }
    return {};
}

/// The samples of a window, oldest first, and whether it holds its minimum.
template <class S>
struct WindowNow {
    list<typename S::value_type> samples{};
    bool all_valid{};
};

/// END-9: what a window of the form `S` holds once a value arrives: whether one that
/// arrived `age` ago stays, with `newer` values after it, and whether `count` values
/// over `span` are its minimum.
template <class S>
struct window_bounds;
template <class V, std::size_t Max, std::size_t Min>
struct window_bounds<hgraph::TSW<V, Max, Min>> {
    static bool keeps(std::size_t newer, auto) { return newer < Max; }
    static bool full(std::size_t count, auto) { return count >= std::max(Min, std::size_t{1}); }
};
template <class V, std::int64_t Max, std::int64_t Min>
struct window_bounds<hgraph::TSWDuration<V, Max, Min>> {
    static bool keeps(std::size_t, auto age) { return age <= std::chrono::microseconds{Max}; }
    static bool full(std::size_t count, auto span) { return count != 0 && span >= std::chrono::microseconds{Min}; }
};

/// TIME-7, TYPE-11: the window `began` as the evaluation began, with what `writes` hold
/// over it. Asked only where there is a write.
template <class S, class E>
WindowNow<S> window_after(const keyed_detail::KeyedWrites<S>& writes, const E& began) {
    using V = typename S::value_type;
    using Bounds = window_bounds<S>;
    using Age = decltype(hgraph::DateTime{} - hgraph::DateTime{});
    WindowNow<S> now;
    if (writes.samples.has_value()) {
        // Samples given whole are all of the present time.
        now.samples = *writes.samples;
        now.all_valid = Bounds::full(now.samples.size(), Age{});
        return now;
    }
    Age span{};
    if (!writes.restart && present(began)) {
        const auto& view = viewed(began);
        const hgraph::TSWDataView data = view.data_view();
        const auto time = view.evaluation_time();
        for (std::size_t index = 0; index < data.size(); ++index) {
            const Age age = time - data.time_at(index);
            if (Bounds::keeps(data.size() - index, age)) {
                if (now.samples.empty()) {
                    span = age;
                }
                now.samples.push_back(data.at(index).template checked_as<V>());
            }
        }
    }
    if (writes.arrival.has_value()) {
        now.samples.push_back(window_arrival<V>::value(*writes.arrival));
    }
    now.all_valid = Bounds::full(now.samples.size(), span);
    return now;
}

/// TIME-1, TIME-7: the whole value that `writes` make of `began`, the endpoint as
/// the evaluation began, which has no parts: a dictionary of entries with parts read
/// entry by entry, a set's or another dictionary's changes over what it held, or the
/// last value written. Nothing where it cannot be read whole. Asked only where there
/// is a write.
template <class S, class E>
std::optional<schema_value_t<S>> whole_after(const keyed_detail::KeyedWrites<S>& writes, const E& began) {
    using Value = schema_value_t<S>;
    if constexpr (is_window<S>::value) {
        auto now = window_after(writes, began);
        return now.all_valid ? std::optional<Value>{std::move(now.samples)} : std::nullopt;
    } else if constexpr (parts_within<S>) {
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

/// How many positions the list `values`, a view, a `Child` or a `DataPart`, has.
template <class E>
std::size_t length_of(const E& values) {
    return present(values) ? viewed(values).size() : 0;
}

/// The position `index` of the list `values`, a view, a `Child` or a `DataPart`. One
/// that a list that grows has not is a `Child` that is not present, or has no data.
template <class E>
auto position_of(const E& values, std::size_t index) {
    if constexpr (growing_list<schema_of<E>> && !requires { values.data; }) {
        using V = std::remove_cvref_t<decltype(viewed(values)[index])>;
        return index < length_of(values) ? Child<V>{viewed(values)[index]} : Child<V>{};
    } else if constexpr (is_child<E>::value) {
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

    /// `gone`: the evaluation has taken what `original` holds, with the entry, the
    /// dictionary or the list that it is in, and has written nothing of it since.
    /// `there`: false of a position past the end of a list that grows.
    StagedPart(W* writes, E original, bool entry = false, bool gone = false, bool there = true)
        : writes_(writes), original_(std::forward<E>(original)), entry_(entry), gone_(gone), there_(there) {}

    /// END-7, TIME-9: whether it is valid after the actions so far. What has parts is
    /// where a part is.
    [[nodiscard]] bool staged_valid() const {
        if (writes_ == nullptr) {
            return !gone_ && fn_valid(original_);
        }
        if constexpr (!detail::staged_parts<schema>) {
            if constexpr (detail::is_dict<Value>::value && detail::can_resize<schema>) {
                // END-7: its entries can have a length and no value.
                if (writes_->state.action == Action::Written) {
                    return dictionary_holds(writes_->writes, data());
                }
            }
            return valid_after(writes_->state);
        } else if constexpr (detail::growing_list<schema>) {
            if (!writes_->touched) {
                return fn_valid(original_);
            }
            if (writes_->size == 0) {
                return !writes_->cleared;
            }
            for (std::size_t index = 0; index < writes_->size; ++index) {
                if (fn_valid((*this)[index])) {
                    return true;
                }
            }
            return false;
        } else if constexpr (detail::part_total<schema> == 0) {
            return valid_after(writes_->whole);
        } else {
            return any_part([](const auto& part) { return fn_valid(part); });
        }
    }
    [[nodiscard]] bool valid() const { return staged_valid(); }

    /// What `detail::parts` asks of a list's position: whether the list has it.
    [[nodiscard]] bool present() const noexcept { return there_; }

    /// Whether the dictionary has this one, an entry of it, after the writes so far.
    [[nodiscard]] bool held_entry() const { return writes_ != nullptr || (!gone_ && detail::present(original_)); }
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

    /// The position `index` of a list that grows, to read: one that the evaluation has
    /// not written has no record, and none is made of it.
    auto operator[](std::size_t index) const
        requires detail::growing_list<schema>
    {
        auto began = detail::position_of(original_, index);
        using Part = const detail::part_writes_t<typename detail::list_schema<schema>::element>;
        const bool there = index < size();
        Part* part = nullptr;
        bool gone = gone_ || !there;
        if (there && writes_ != nullptr && writes_->touched) {
            part = writes_->find(index);
            gone = part == nullptr && writes_->dropped(index);
        }
        return StagedPart<decltype(began), Part>{part, std::move(began), false, gone, there};
    }

    /// The same position, to change. One past the end is not there, and has no record.
    auto written(std::size_t index) const
        requires(detail::growing_list<schema> && !std::is_const_v<W>)
    {
        auto began = detail::position_of(original_, index);
        using Part = detail::part_writes_t<typename detail::list_schema<schema>::element>;
        if (index >= size()) {
            // END-11: a position that is not there is no write of the list.
            return StagedPart<decltype(began), Part>{nullptr, std::move(began), false, true, false};
        }
        touch();
        return StagedPart<decltype(began), Part>{&writes_->at(index, detail::part_data(data(), index)),
                                                 std::move(began)};
    }

    /// TYPE-16e: the list has `size` positions from here on. Those dropped are forgotten.
    void resize(std::size_t size) const
        requires(detail::growing_list<schema> && !std::is_const_v<W>)
    {
        touch();
        writes_->resize(size);
    }

    /// The position `index` of a fixed list.
    auto operator[](std::size_t index) const
        requires(detail::list_schema<schema>::value && !detail::growing_list<schema>)
    {
        auto began = detail::position_of(original_, index);
        using Part = std::remove_pointer_t<decltype(writes_->position(index))>;
        return StagedPart<decltype(began), Part>{writes_ == nullptr ? nullptr : writes_->position(index),
                                                    std::move(began), false, writes_ == nullptr && gone_};
    }
    [[nodiscard]] std::size_t size() const
        requires detail::list_schema<schema>::value
    {
        if constexpr (detail::growing_list<schema>) {
            if (writes_ != nullptr && writes_->touched) {
                return writes_->size;
            }
            return gone_ ? 0 : detail::length_of(original_);
        } else {
            return detail::list_schema<schema>::size;
        }
    }

    /// Whether a list that grows has positions here, which outlive its last value
    /// (TYPE-16h): what holds the list is then not invalidated whole.
    [[nodiscard]] bool keeps_positions() const {
        if constexpr (!detail::can_resize<schema> || !detail::staged_parts<schema>) {
            return false;
        } else if constexpr (detail::growing_list<schema>) {
            return size() != 0;
        } else {
            return any_part([](const auto& part) { return part.keeps_positions(); });
        }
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

    /// END-9: whether a window holds its minimum.
    [[nodiscard]] bool staged_all_valid() const
        requires detail::is_window<schema>::value
    {
        if (cleared()) {
            return false;
        }
        if (writes_ == nullptr || writes_->state.action == Action::None) {
            return fn_all_valid(original_);
        }
        return detail::window_after(writes_->writes, original_).all_valid;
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

    /// Gives `look` the record, or null, the data as the evaluation began, and whether
    /// that is gone.
    template <class F>
    void peek(F&& look) const {
        look(static_cast<const W*>(writes_), data(), gone_);
    }

    /// Gives `look` this place, to read.
    template <class F>
    void state(F&& look) const {
        look(*this);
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
        } else if constexpr (detail::growing_list<schema>) {
            touch();
            writes_->clear();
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
        if constexpr (detail::can_resize<schema>) {
            // TYPE-16: a list with no value can have positions.
            return detail::data_if_present(original_);
        } else if (fn_valid(original_)) {
            return detail::data_of(original_);
        }
        return {};
    }

    void touch() const
        requires detail::growing_list<schema>
    {
        if (!writes_->touched) {
            writes_->touch(detail::length_of(original_), fn_valid(original_));
        }
    }

    W* writes_;
    E original_;
    bool entry_;
    bool gone_;
    bool there_;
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
    /// TIME-7, TYPE-11: a V written to a window, where its delta is another type.
    template <class P>
        requires is_window<schema_of<P>>::value
    static void arrival(const P& out, const typename schema_of<P>::value_type& value) {
        out.record(window_arrival<typename schema_of<P>::value_type>::of(value), std::source_location::current());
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
    auto of(const auto& whole) const { return whole.template own_child<I>(); }

    template <class W, class F>
    void operator()(W& writes, const hgraph::TSDataView& held, F&& change) const {
        change(*writes.template field<I>(), part_data(held, I));
    }
};
struct PositionStep {
    std::size_t index;

    auto of(const auto& whole) const { return whole[index]; }

    template <class W, class F>
    void operator()(W& writes, const hgraph::TSDataView& held, F&& change) const {
        change(*writes.position(index), part_data(held, index));
    }
};

/// The same to a position of a list of the form `S` that grows, which the write
/// extends to hold it (TYPE-16).
template <class S>
struct GrowingStep {
    std::size_t index;

    auto of(const auto& whole) const { return whole[index]; }

    template <class W, class F>
    void operator()(W& writes, const hgraph::TSDataView& held, F&& change) const {
        const StagedPart<DataPart<S>, W> whole{&writes, DataPart<S>{same_data(held)}};
        if (index >= whole.size()) {
            whole.resize(index + 1);
        }
        whole.written(index).edit(std::forward<F>(change), std::source_location::current());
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
        using Step = std::conditional_t<growing_list<S>, GrowingStep<S>, PositionStep>;
        return EntryPart<typename list_schema<S>::element, Place, Step>{self(), {index}};
    }
    [[nodiscard]] std::size_t size() const
        requires list_schema<S>::value
    {
        if constexpr (growing_list<S>) {
            std::size_t held = 0;
            state([&held](const auto& now) { held = now.size(); });
            return held;
        } else {
            return list_schema<S>::size;
        }
    }

    /// Gives `look` what the writes so far have made of the place, to read. It writes
    /// nothing, so no key and no position is added.
    template <class F>
    void state(F&& look) const {
        self().peek([&look](const auto* writes, const hgraph::TSDataView& held, bool gone) {
            using W = std::remove_pointer_t<decltype(writes)>;
            look(StagedPart<DataPart<S>, W>{writes, DataPart<S>{same_data(held)}, false, gone});
        });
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
        template <class V>
            requires is_window<S>::value
        static void arrival(const EntryPart& out, const V& value) {
            out.publish(value, std::source_location::current());
        }
    };

    EntryPart(Parent parent, Step step) : parent_(std::move(parent)), step_(step) {}

    /// Gives `change` the record of this part, and its data as the evaluation began.
    template <class F>
    void edit(F&& change, std::source_location where) const {
        parent_.edit([&](auto& writes, const hgraph::TSDataView& held) { step_(writes, held, change); }, where);
    }

    /// Gives `look` what the writes so far are of this part, as `StagedPart::peek` does.
    template <class F>
    void peek(F&& look) const {
        using Whole = typename Parent::schema;
        parent_.peek([&](const auto* writes, const hgraph::TSDataView& held, bool gone) {
            using W = std::remove_pointer_t<decltype(writes)>;
            step_.of(StagedPart<DataPart<Whole>, W>{writes, DataPart<Whole>{same_data(held)}, false, gone})
                .peek(look);
        });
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

} // namespace detail

/// `out[index]` of a list that grows, in an evaluation that holds its writes, as the
/// place that an assignment writes (TIME-7, GEN-20). One at or past the end extends the
/// list, by the write and not by making the place: a write that fails for what its delta
/// names leaves the length as it was (ERR-8).
template <class O>
    requires(detail::staged_place<O> && detail::growing_list<schema_of<O>>)
auto out_position(const O& out, i64 index, std::source_location where = std::source_location::current()) {
    const std::size_t held = out.size();
    const std::size_t position = index >= 0 && static_cast<std::uint64_t>(index) >= held
                                     ? static_cast<std::size_t>(index)
                                     : detail::list_position(index, held, where);
    if constexpr (requires { out.writer(); }) {
        using S = schema_of<O>;
        using Writer = decltype(out.writer());
        return detail::EntryPart<typename detail::list_schema<S>::element, Writer, detail::GrowingStep<S>>{
            out.writer(), {position}};
    } else {
        return out[position];
    }
}

namespace detail {

// ---- The end of the evaluation ---------------------------------------------

/// Gives `out`, hgraph's, each part that `writes` sets, once. Asked where there is one.
template <class S, class O>
void give_updates(const LeafWrites<S>& writes, const O& out) {
    writes.writes.publish_to(out);
}
template <class S, class O>
void give_updates(const keyed_detail::KeyedWrites<S>& writes, const O& out) {
    if constexpr (growing_list<S>) {
        // TYPE-16e: the length moves once, whatever it was on the way.
        const std::size_t before = out.size();
        if (writes.moves_size()) {
            resized(out, writes.size);
        } else {
            remember_list_value(out.base());
        }
        for (std::size_t index = before; index < writes.size; ++index) {
            const auto* part = writes.find(index);
            if ((part == nullptr || !part->updates()) && out[index].valid()) {
                invalidated(out[index]);
            }
        }
        for (const auto& [index, part] : writes.positions) {
            if (part.updates()) {
                give_updates(part, written_position(out, index));
            }
        }
    } else if constexpr (part_total<S> == 0) {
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

template <class S, class O>
void give_losses(const LeafWrites<S>& writes, const O& out);
template <class S, class O>
void give_losses(const keyed_detail::KeyedWrites<S>& writes, const O& out);

/// Invalidates the position `index` of the list `out`, which loses what `part` says.
template <class W, class O>
void give_lost_position(const W& part, const O& out, std::size_t index) {
    const auto to = out[index];
    if constexpr (tracked_position<schema_of<decltype(to)>>) {
        // END-5: the list keeps what the position held for its readers.
        if (!all_lost(part, to)) {
            writing_position(out.base(), index, PositionWrite::Invalidate);
        } else if (fn_valid(to) && removing_position(out.base(), index)) {
            return;
        }
    }
    give_losses(part, to);
}

/// Clears the position `index` of the list `out` that grows, which the evaluation
/// dropped and gave again with nothing in it (TYPE-16).
template <class O>
void give_dropped_position(const O& out, std::size_t index) {
    const auto to = out[index];
    if constexpr (tracked_position<schema_of<decltype(to)>>) {
        if (fn_valid(to) && removing_position(out.base(), index)) {
            return;
        }
    }
    cleared_child(to);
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
    if constexpr (growing_list<S>) {
        if (writes.cleared) {
            // END-4: its length goes too, also where it held no value.
            cleared_child(out);
            return;
        }
        // TYPE-16h: one that lost every value keeps its positions.
        remember_list_value(out.base());
        for (std::size_t index = writes.kept; index < std::min(writes.size, writes.began); ++index) {
            if (writes.find(index) == nullptr) {
                give_dropped_position(out, index);
            }
        }
        for (const auto& [index, part] : writes.positions) {
            if (part.losses()) {
                give_lost_position(part, out, index);
            }
        }
    } else if (all_lost(writes, out) && !StagedPart<const O&, const keyed_detail::KeyedWrites<S>>{&writes, out}
                                             .keeps_positions()) {
        if constexpr (can_resize<S>) {
            // The lengths in it go too, also where it held no value.
            cleared_child(out);
        } else if (fn_valid(out)) {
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
            if (writes.parts[index].losses()) {
                give_lost_position(writes.parts[index], out, index);
            }
        }
    }
}

} // namespace detail

namespace keyed_detail {

/// The end of an evaluation for the record `Writes` of a form with parts, which says
/// what it `updates` and what it `losses`. A base that is given the class it is a base
/// of, so that both records share it with no virtual call.
template <class Writes>
struct SettledParts {
    [[nodiscard]] bool has_change() const { return self().updates() || self().losses(); }

    /// The one write of hgraph's `out`. What is set comes first, so that what keeps a
    /// valid part stays valid throughout (TYPE-16i).
    template <class O>
    void publish_to(const O& out) const {
        if (self().updates()) {
            detail::give_updates(self(), out);
        }
        if (self().losses()) {
            detail::give_losses(self(), out);
        }
    }

  private:
    const Writes& self() const { return static_cast<const Writes&>(*this); }
};

/// What an evaluation holds of a struct, a tuple, a fixed list or a nullable with
/// parts: the record of each part (TIME-7). Nothing is held of the whole but where it
/// has no part.
template <class S>
    requires(detail::staged_parts<S> && !detail::growing_list<S>)
struct KeyedWrites<S> : SettledParts<KeyedWrites<S>> {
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

/// What an evaluation holds of a list that grows: the length so far, and the record of
/// each position written. The positions that it held as the evaluation began are its
/// own up to `kept`, the least length so far, and were dropped from there on. So what
/// is held follows the positions written, and not the list's length (TYPE-16e, TIME-7).
template <class S>
    requires(detail::staged_parts<S> && detail::growing_list<S>)
struct KeyedWrites<S> : SettledParts<KeyedWrites<S>> {
    using Part = detail::part_writes_t<typename detail::list_schema<S>::element>;
    static constexpr bool keeps_keys = Part::keeps_keys;

    template <class D>
    void record(const hgraph::TSDataView& original, const D& delta,
                std::source_location where = std::source_location::current()) {
        hglrt::publish(place(original), delta, where);
    }

    /// `value`, given whole, gives every position and the length. A position that
    /// stays keeps its record, and with it the keys held there (TYPE-25.4).
    template <class V>
    void replace(const hgraph::TSDataView& original, const V& value, std::source_location where) {
        hglrt::publish(place(original), value, where);
    }

    /// `replace` of what the list is in: the same of the keys in each position.
    void keep_keys(const KeyedWrites& before) {
        for (auto& [index, part] : positions) {
            if (const Part* earlier = before.find(index)) {
                part.keep_keys(*earlier);
            }
        }
    }

    void withdraw(const hgraph::TSDataView& original) { place(original).invalidate(); }

    /// The first change: the list had `length` positions, and `valid` says whether it
    /// was valid.
    void touch(std::size_t length, bool valid) {
        touched = true;
        held = valid;
        began = kept = size = length;
    }

    /// The list has `length` positions from here on. A write gives an empty one a value.
    void resize(std::size_t length) {
        positions.erase(positions.lower_bound(length), positions.end());
        kept = std::min(kept, length);
        size = length;
        cleared = false;
    }

    /// END-4: it loses its value, and its length.
    void clear() {
        resize(0);
        cleared = true;
    }

    /// Whether the evaluation has dropped what the position `index` held.
    [[nodiscard]] bool dropped(std::size_t index) const { return index >= kept; }

    /// What is written of the position `index`, or null.
    [[nodiscard]] const Part* find(std::size_t index) const {
        const auto found = positions.find(index);
        return found == positions.end() ? nullptr : &found->second;
    }

    /// The record of the position `index`, whose data was `original` as the evaluation
    /// began, or none. One that was dropped starts from nothing.
    Part& at(std::size_t index, const hgraph::TSDataView& original) {
        const auto [found, added] = positions.try_emplace(index);
        if (added && dropped(index) && index < began) {
            using C = typename detail::list_schema<S>::element;
            StagedPart<detail::DataPart<C>, Part>{&found->second, detail::DataPart<C>{detail::same_data(original)}}
                .invalidate();
        }
        return found->second;
    }

    /// Whether hgraph is given a length: another one, or none for a list with no value,
    /// which is then valid and empty (TIME-7).
    [[nodiscard]] bool moves_size() const { return size != began || (size == 0 && !held); }

    [[nodiscard]] bool updates() const {
        return touched && !cleared && (moves_size() || any([](const auto& part) { return part.updates(); }));
    }
    [[nodiscard]] bool losses() const {
        if (!touched) {
            return false;
        }
        if (cleared) {
            return held || began != 0;
        }
        return kept < std::min(size, began) || any([](const auto& part) { return part.losses(); });
    }
    std::map<std::size_t, Part> positions{};
    std::size_t began{};
    std::size_t kept{};
    std::size_t size{};
    bool touched{};
    bool held{};
    /// It was invalidated whole, and not written since.
    bool cleared{};

  private:
    auto place(const hgraph::TSDataView& original) {
        return StagedPart<detail::DataPart<S>, KeyedWrites>{this, detail::DataPart<S>{detail::same_data(original)}};
    }

    template <class F>
    bool any(const F& ask) const {
        return std::any_of(positions.begin(), positions.end(),
                           [&ask](const auto& position) { return ask(position.second); });
    }
};

/// What an evaluation holds of a window: the value that arrives, the last one written
/// (TYPE-11: "A window takes at most one value a cycle"), or the samples that a parent
/// given whole gives it. `restart`: the evaluation dropped what the window held, so
/// that goes, and every exit to come of it, before the value arrives.
template <class S>
    requires detail::is_window<S>::value
struct KeyedWrites<S> {
    using Delta = typename endpoint_read<S>::delta_type;
    using Samples = schema_value_t<S>;
    static constexpr bool keeps_keys = false;

    void record(const hgraph::TSDataView&, const Delta& value,
                std::source_location = std::source_location::current()) {
        arrival = value;
        samples.reset();
    }

    void replace(const hgraph::TSDataView&, const Samples& value, std::source_location) {
        samples = value;
        arrival.reset();
    }

    void withdraw(const hgraph::TSDataView&) {
        arrival.reset();
        samples.reset();
        restart = true;
    }

    [[nodiscard]] bool has_change() const { return arrival.has_value() || samples.has_value(); }

    template <class O>
    void publish_to(const O& out) const {
        if (samples.has_value()) {
            publisher<S>::whole(out, *samples, std::source_location::current());
        } else if (arrival.has_value() && restart) {
            detail::window_refill(out, detail::window_arrival<typename S::value_type>::value(*arrival));
        } else if (arrival.has_value()) {
            publisher<S>::change(out, *arrival, std::source_location::current());
        }
    }

    std::optional<Delta> arrival{};
    std::optional<Samples> samples{};
    bool restart{};
};

} // namespace keyed_detail

/// The one write of a result with parts that its evaluation can write more than once
/// (TIME-7, END-5): a struct, a tuple, a list, or a nullable with parts. The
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
