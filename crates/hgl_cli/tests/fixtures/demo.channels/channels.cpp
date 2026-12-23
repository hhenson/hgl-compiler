#include "channels.hpp"

#include <string>

#include <hglrt/testing.h>

namespace hgl_native::demo_hgl::channels_hgl::n_
{
namespace
{
/// An error of the code `code`.
::hglrt::error coded(const ::std::string& code) { return ::hglrt::make_error("the link said so", code); }

/// Ends the run at the last beat.
struct Rest final : rest_hgl
{
    static constexpr ::hgraph::Int beats = 3;
    void start() override {}
    void stop() override {}
    void on_input(const ::hgraph::Int& beat) override
    {
        if (beat == beats) { ::hglrt::testing::stop_run(); }
    }
};

/// Gives the number of each step, which `Ear` has it offer.
struct Guide final : guide_hgl
{
    explicit Guide(connector& out) : out{out} {}
    void start() override { of_run = this; }
    void stop() override { of_run = nullptr; }
    connector& out;
    /// The one of the run under way: a process makes one run at a time.
    static inline Guide* of_run = nullptr;
};

/// Counts what is heard, and moves the case on as `answers` says.
struct Ear final : ear_hgl
{
    Ear(const options& given, connector& out) : answers{given.answers_hgl}, out{out} {}
    void start() override
    {
        if (Guide::of_run != nullptr) { (void)Guide::of_run->out.try_send(0); }
        move_on();
    }
    void stop() override {}
    void on_input(const ::hgraph::Str&) override
    {
        ++heard;
        move_on();
    }
    /// Takes each step that has all its answers. One with none is given with
    /// the next: a call takes one arrival in a cycle, so each has its own.
    void move_on()
    {
        while (step < answers.size() && heard == answers[step] - '0')
        {
            heard = 0;
            if (++step == answers.size())
            {
                for (::hgraph::Int beat = 1; beat <= Rest::beats; ++beat) { (void)out.try_send(beat); }
            }
            else if (Guide::of_run != nullptr) { (void)Guide::of_run->out.try_send(static_cast<::hgraph::Int>(step)); }
        }
    }
    ::std::string answers;
    connector& out;
    ::std::size_t step = 0;
    int heard = 0;
};

/// Gives back what it is sent, and first the numbers its options say.
struct Socket final : socket_hgl
{
    Socket(const options& given, connector& out) : given{given}, out{out} {}
    void start() override
    {
        for (::hgraph::Int next = 0; next < given.count_hgl; ++next)
        {
            // One that finds the queue full is dropped.
            (void)out.try_send(given.first_hgl + next);
        }
    }
    void stop() override {}
    void on_input(const ::hgraph::Int& value) override { (void)out.try_send(value); }
    options given;
    connector& out;
};

/// Its status goes through the table of SVC-33.
struct Flaky final : flaky_hgl
{
    explicit Flaky(connector& out) : out{out} {}
    void start() override {}
    void stop() override {}
    void on_input(const ::hgraph::Int&) override
    {
        using enum ::hglrt::channel_status;
        out.set_status(connecting);
        out.set_status(connected);
        out.set_failed(coded("e1"));
        out.set_status(connecting);
        out.set_status(connected);
        out.set_failed(coded("e2"));
        out.set_failed(coded("e3"));
    }
    connector& out;
};

/// Counts its starts, and ends itself where it is sent a number below zero.
struct Mortal final : mortal_hgl
{
    explicit Mortal(connector& out) : out{out} {}
    void start() override
    {
        ++starts;
        (void)out.try_send(::std::unexpected(coded("started " + ::std::to_string(starts))));
    }
    void stop() override {}
    void on_input(const ::hgraph::Int& value) override
    {
        if (value < 0)
        {
            (void)out.try_send(::std::optional<::hgraph::Int>{});
            out.end_failed(coded("ended"));
            return;
        }
        (void)out.try_send(::std::optional<::hgraph::Int>{value});
    }
    connector& out;
    int starts = 0;
};

Side_hgl other(Side_hgl side) { return side == Side_hgl::buy_hgl ? Side_hgl::sell_hgl : Side_hgl::buy_hgl; }

struct Desk final : desk_hgl
{
    explicit Desk(connector& out) : out{out} {}
    void start() override {}
    void stop() override {}
    void on_input(const Order_hgl& value) override
    {
        Order_hgl made{value};
        made.name_hgl += "!";
        made.size_hgl = 1;
        made.also_hgl = {other(value.also_hgl[0]), other(value.also_hgl[1])};
        (void)out.try_send(made);
    }
    connector& out;
};

struct Flipper final : flipper_hgl
{
    explicit Flipper(connector& out) : out{out} {}
    void start() override {}
    void stop() override {}
    void on_input(const Side_hgl& value) override { (void)out.try_send(other(value)); }
    connector& out;
};

struct Painter final : painter_hgl
{
    explicit Painter(connector& out) : out{out} {}
    void start() override {}
    void stop() override {}
    void on_input(const m_::demo_hgl::channels_hgl::kinds_hgl::t_::Item_hgl& value) override
    {
        using Colour = m_::demo_hgl::channels_hgl::kinds_hgl::t_::Colour_hgl;
        (void)out.try_send(value.colour_hgl == Colour::red_hgl ? Colour::green_hgl : Colour::red_hgl);
    }
    connector& out;
};

struct Counting final : counting_hgl
{
    Counting(const options& given, connector& out) : upto{given.upto_hgl}, out{out} {}
    void start() override
    {
        for (::hgraph::Int next = 1; next <= upto; ++next) { (void)out.try_send(next); }
    }
    void stop() override {}
    ::hgraph::Int upto;
    connector& out;
};
}

::std::unique_ptr<ear_hgl> ear_hgl::make(const options& given, connector& out)
{
    return ::std::make_unique<Ear>(given, out);
}
::std::unique_ptr<rest_hgl> rest_hgl::make(const options&, connector&) { return ::std::make_unique<Rest>(); }
::std::unique_ptr<guide_hgl> guide_hgl::make(const options&, connector& out) { return ::std::make_unique<Guide>(out); }
::std::unique_ptr<socket_hgl> socket_hgl::make(const options& given, connector& out)
{
    if (given.absent_hgl.value_or(false)) { return nullptr; }
    return ::std::make_unique<Socket>(given, out);
}
::std::unique_ptr<flaky_hgl> flaky_hgl::make(const options&, connector& out) { return ::std::make_unique<Flaky>(out); }
::std::unique_ptr<mortal_hgl> mortal_hgl::make(const options&, connector& out)
{
    return ::std::make_unique<Mortal>(out);
}
::std::unique_ptr<desk_hgl> desk_hgl::make(const options&, connector& out) { return ::std::make_unique<Desk>(out); }
::std::unique_ptr<flipper_hgl> flipper_hgl::make(const options&, connector& out)
{
    return ::std::make_unique<Flipper>(out);
}
::std::unique_ptr<painter_hgl> painter_hgl::make(const options&, connector& out)
{
    return ::std::make_unique<Painter>(out);
}
::std::unique_ptr<counting_hgl> counting_hgl::make(const options& given, connector& out)
{
    return ::std::make_unique<Counting>(given, out);
}
}
