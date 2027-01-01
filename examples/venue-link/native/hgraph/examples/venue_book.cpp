#include "venue_book.hpp"

#include <algorithm>
#include <stdexcept>
#include <utility>
#include <vector>

namespace hgl_native::examples_hgl::venue_book_hgl::n_
{
namespace
{
/// A venue that prices each symbol, then moves one price and withdraws another.
class Book final : public simulated_book_hgl
{
  public:
    Book(const options& given, connector& out) : first_{given.first_hgl}, out_{out} {}

    void start() override {}
    void stop() override {}

    void on_input(const ::hglrt::set_delta<::hgraph::Str>& asked) override
    {
        // A set has no order: this venue prices by name.
        ::std::vector<::hgraph::Str> symbols{asked.added.begin(), asked.added.end()};
        ::std::ranges::sort(symbols);
        // Each names a symbol of its own, so all of these arrive as one.
        for (const ::hgraph::Str& symbol : symbols) { offer({.updated = {{symbol, first_}}}); }
        if (symbols.size() < 2) { return; }
        // The first symbol again: that is an arrival of its own, which the
        // withdrawal of another symbol joins.
        offer({.updated = {{symbols.front(), first_ + 1.0}}});
        offer({.removed = {symbols.back()}});
    }

  private:
    /// Offers one change. One for a real venue would deal with a full queue:
    /// here nothing but this fills it.
    void offer(::hglrt::dict_delta<::hgraph::Str, ::hgraph::Float> change)
    {
        if (!out_.try_send(::std::move(change))) { throw ::std::runtime_error{"the queue is full"}; }
    }

    const ::hgraph::Float first_;
    connector& out_;
};
}

::std::unique_ptr<simulated_book_hgl> simulated_book_hgl::make(const options& given, connector& out)
{
    return ::std::make_unique<Book>(given, out);
}
}
