#include "shapes.hpp"

#include <algorithm>
#include <stdexcept>
#include <string>
#include <thread>
#include <utility>
#include <vector>

namespace hgl_native::demo_hgl::channels_hgl::shapes_hgl::n_
{
namespace
{
using ::std::string;

string text(Level_hgl level) { return level == Level_hgl::low_hgl ? "low" : "high"; }
string text(const Piece_hgl& piece) { return ::std::to_string(piece.id_hgl) + " " + text(piece.level_hgl); }

/// `parts` in the order of their text: a set and a dictionary promise none.
string joined(::std::vector<string> parts, bool sorted = true)
{
    if (sorted) { ::std::ranges::sort(parts); }
    string all;
    for (const string& part : parts) { all += (all.empty() ? "" : ", ") + part; }
    return all;
}
template <class Pieces>
string row(const Pieces& pieces)
{
    ::std::vector<string> parts;
    for (const Piece_hgl& piece : pieces) { parts.push_back(text(piece)); }
    return joined(parts, false);
}

/// Has `out` take `offer`, which it is to accept.
template <class Out, class Offer>
void offered(Out& out, Offer offer)
{
    if (!out.try_send(::std::move(offer))) { throw ::std::logic_error("an offer was refused"); }
}

/// CSVC-20.7: offer the same delta on the return trip.
template <class Base, class Change>
struct Relay final : Base
{
    using Connector = typename Base::connector;
    explicit Relay(Connector& out) : out{out} {}
    void start() override {}
    void stop() override {}
    void on_input(const Change& value) override { offered(out, value); }
    Connector& out;
};

/// Answers each value it is given with its text.
struct Describer final : describer_hgl
{
    explicit Describer(connector& out) : out{out} {}
    void start() override {}
    void stop() override {}
    void on_input(const Shape_hgl& value) override
    {
        ::std::vector<string> streams;
        for (const auto& [id, level] : value.streams_hgl) { streams.push_back(::std::to_string(id) + " " + text(level)); }
        const auto& [number, level] = value.at_hgl;
        offered(out, row(value.pieces_hgl) + "; " + joined(streams) + "; " +
                     joined({value.seen_hgl.begin(), value.seen_hgl.end()}) + "; " + ::std::to_string(number) +
                     " " + text(level) + "; " + row(value.two_hgl) + "; " +
                     (value.last_hgl ? text(*value.last_hgl) : "none"));
    }
    connector& out;
};
struct Keyer final : keyer_hgl
{
    explicit Keyer(connector& out) : out{out} {}
    void start() override {}
    void stop() override {}
    void on_input(const ::hglrt::dict<Level_hgl, Piece_hgl>& value) override
    {
        ::std::vector<string> parts;
        for (const auto& [level, piece] : value) { parts.push_back(text(level) + " " + text(piece)); }
        offered(out, joined(parts));
    }
    connector& out;
};
struct Counter final : counter_hgl
{
    explicit Counter(connector& out) : out{out} {}
    void start() override {}
    void stop() override {}
    void on_input(const ::hglrt::set<Level_hgl>& value) override
    {
        ::std::vector<string> parts;
        for (const Level_hgl level : value) { parts.push_back(text(level)); }
        offered(out, joined(parts));
    }
    connector& out;
};

/// Gives two quotes of each symbol it is asked for, by name, from a thread that
/// waits for room.
struct Quoter final : quoter_hgl
{
    explicit Quoter(connector& out) : out{out} {}
    ~Quoter() override
    {
        if (reader.joinable()) { reader.join(); }
    }
    void start() override {}
    void stop() override {}
    void on_input(const ::hglrt::set<::hgraph::Str>& asked) override
    {
        ::std::vector<string> symbols{asked.begin(), asked.end()};
        ::std::ranges::sort(symbols);
        reader = ::std::thread{[this, symbols] {
            for (const ::hgraph::Int round : {1, 2})
            {
                for (const string& symbol : symbols) { out.send_blocking({symbol, round}); }
            }
        }};
    }
    connector& out;
    ::std::thread reader;
};
struct Batcher final : batcher_hgl
{
    explicit Batcher(connector& out) : out{out} {}
    void start() override {}
    void stop() override {}
    void on_input(const ::std::tuple<::hgraph::Int, Level_hgl>& value) override
    {
        const auto& [number, level] = value;
        offered(out, ::std::to_string(number) + " " + text(level));
    }
    connector& out;
};
struct Sink final : sink_hgl
{
    void start() override {}
    void stop() override {}
    void on_input(const ::hglrt::result<Piece_hgl>&) override {}
};

struct EmptyResponder final : empty_responder_hgl
{
    explicit EmptyResponder(connector& out) : out{out} {}
    void start() override {}
    void stop() override {}
    void on_input(const ::hglrt::list<Empty_hgl>& values) override
    {
        if (!values.empty()) { throw ::std::logic_error("expected an empty list"); }
        offered(out, ::hglrt::set<Empty_hgl>{});
    }
    connector& out;
};

/// Has `out` refuse `offer`, which removes what is no field of its struct
/// (TYPE-16i, `value.no_field`).
template <class Out, class Offer>
void misnamed(Out& out, Offer offer)
{
    try
    {
        // It is to throw: whatever it answers instead is the failure below.
        (void)out.try_send(::std::move(offer));
    }
    catch (const ::std::exception& refusal)
    {
        if (string{refusal.what()}.contains("which is no field of its struct")) { return; }
        throw;
    }
    throw ::std::logic_error("an offer that removes what is no field was taken");
}

/// An adaptor that makes its offers as it starts.
template <class Adaptor, auto offers>
struct Offering final : Adaptor
{
    explicit Offering(typename Adaptor::connector& out) : out{out} {}
    void start() override { offers(out); }
    void stop() override {}
    typename Adaptor::connector& out;
};

constexpr auto low = Level_hgl::low_hgl;
constexpr auto high = Level_hgl::high_hgl;

void boards(boarder_hgl::connector& out)
{
    offered(out, Board_hgl::delta{.levels_hgl = {{.updated = {{0, low}, {1, high}}}},
                                  .last_hgl = {high},
                                  .piece_hgl = {{.id_hgl = 4, .level_hgl = low}},
                                  .note_hgl = "a"});
    offered(out, Board_hgl::delta{.levels_hgl = {{.updated = {{0, high}}, .size_modified = 1}}});
    offered(out, Board_hgl::delta{.last_hgl = ::hglrt::nullable_delta<Level_hgl>{}, .piece_hgl = {{.level_hgl = high}}});
    offered(out, Board_hgl::delta{.note_hgl = "b", .removed = {"last"}});
    offered(out, Board_hgl::delta{.piece_hgl = {{.removed = {"id"}}}});
    misnamed(out, Board_hgl::delta{.removed = {"price"}});
    misnamed(out, Board_hgl::delta{.piece_hgl = {{.removed = {"last"}}}});
}
void pieces(piecer_hgl::connector& out)
{
    using Change = ::hglrt::dict_delta<::hgraph::Int, Piece_hgl, Piece_hgl::delta>;
    offered(out, Change{.updated = {{1, {.id_hgl = 1, .level_hgl = low}}, {2, {.id_hgl = 2, .level_hgl = low}}}});
    offered(out, Change{.updated = {{1, {.level_hgl = high}}}, .removed = {2}});
    offered(out, Change{.updated = {{1, {.removed = {"id"}}}}});
    misnamed(out, Change{.updated = {{1, {.removed = {"last"}}}}});
}
void choices(chooser_hgl::connector& out)
{
    offered(out, high);
    offered(out, ::hglrt::nullable_delta<Level_hgl>{});
}
void level_set(setter_hgl::connector& out)
{
    offered(out, ::hglrt::set_delta<Level_hgl>{.added = {low}});
    offered(out, ::hglrt::set_delta<Level_hgl>{.added = {high}, .removed = {low}});
}
void level_list(lister_hgl::connector& out)
{
    using Change = ::hglrt::list_delta<::hglrt::list<Level_hgl>>;
    offered(out, Change{.updated = {{0, low}, {1, high}}});
    offered(out, Change{.updated = {{0, high}}, .size_modified = 1});
}
void held(holder_hgl::connector& out)
{
    offered(out, Piece_hgl{9, low});
    offered(out, ::hglrt::nullable_delta<Piece_hgl>{});
}
}

::std::unique_ptr<relay_numbers_hgl> relay_numbers_hgl::make(const options&, connector& out)
{
    return ::std::make_unique<Relay<relay_numbers_hgl, ::hglrt::set_delta<::hgraph::Int>>>(out);
}
::std::unique_ptr<relay_grades_hgl> relay_grades_hgl::make(const options&, connector& out)
{
    return ::std::make_unique<Relay<relay_grades_hgl, Grades_hgl::delta>>(out);
}
::std::unique_ptr<describer_hgl> describer_hgl::make(const options&, connector& out)
{
    return ::std::make_unique<Describer>(out);
}
::std::unique_ptr<keyer_hgl> keyer_hgl::make(const options&, connector& out) { return ::std::make_unique<Keyer>(out); }
::std::unique_ptr<counter_hgl> counter_hgl::make(const options&, connector& out)
{
    return ::std::make_unique<Counter>(out);
}
::std::unique_ptr<quoter_hgl> quoter_hgl::make(const options&, connector& out) { return ::std::make_unique<Quoter>(out); }
::std::unique_ptr<batcher_hgl> batcher_hgl::make(const options&, connector& out)
{
    return ::std::make_unique<Batcher>(out);
}
::std::unique_ptr<sink_hgl> sink_hgl::make(const options&, connector&) { return ::std::make_unique<Sink>(); }
::std::unique_ptr<empty_responder_hgl> empty_responder_hgl::make(const options&, connector& out)
{
    return ::std::make_unique<EmptyResponder>(out);
}
::std::unique_ptr<boarder_hgl> boarder_hgl::make(const options&, connector& out)
{
    return ::std::make_unique<Offering<boarder_hgl, boards>>(out);
}
::std::unique_ptr<piecer_hgl> piecer_hgl::make(const options&, connector& out)
{
    return ::std::make_unique<Offering<piecer_hgl, pieces>>(out);
}
::std::unique_ptr<chooser_hgl> chooser_hgl::make(const options&, connector& out)
{
    return ::std::make_unique<Offering<chooser_hgl, choices>>(out);
}
::std::unique_ptr<setter_hgl> setter_hgl::make(const options&, connector& out)
{
    return ::std::make_unique<Offering<setter_hgl, level_set>>(out);
}
::std::unique_ptr<lister_hgl> lister_hgl::make(const options&, connector& out)
{
    return ::std::make_unique<Offering<lister_hgl, level_list>>(out);
}
::std::unique_ptr<holder_hgl> holder_hgl::make(const options&, connector& out)
{
    return ::std::make_unique<Offering<holder_hgl, held>>(out);
}
}
