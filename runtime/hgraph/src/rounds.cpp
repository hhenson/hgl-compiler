// The layouts of a round of a dispatch (rounds.h).
#include <hglrt/composing.h>
#include <hglrt/failure.h>
#include <hglrt/rounds.h>

#include <format>
#include <stdexcept>
#include <utility>

namespace hglrt {

namespace detail {

namespace {

/// The table whose layout is being wired on this thread, the innermost.
thread_local std::shared_ptr<Layouts> wired_table;

/// Has `table` be that one while it lives.
class WiredTable {
  public:
    explicit WiredTable(std::shared_ptr<Layouts> table) : around_(std::exchange(wired_table, std::move(table))) {}
    ~WiredTable() { wired_table = std::move(around_); }
    WiredTable(const WiredTable&) = delete;
    WiredTable& operator=(const WiredTable&) = delete;

  private:
    std::shared_ptr<Layouts> around_;
};

} // namespace

std::size_t Layouts::refer(std::string_view arm, std::any values, Same same, Make make, std::source_location where) {
    for (std::size_t number = 0; number < laid_.size(); ++number) {
        if (laid_[number].arm == arm && same(laid_[number].values, values)) {
            return number;
        }
    }
    if (laid_.size() >= bound_) {
        fail(codes::graph_instance_limit,
             std::format("the calls of a dispatch on a part ask for more than {} graphs, each for other values", bound_),
             where);
    }
    laid_.push_back({std::string{arm}, std::move(values), std::move(make), std::nullopt});
    return laid_.size() - 1;
}

void Layouts::lay_out(hgraph::Wiring& wiring) {
    const WiredTable table{shared_from_this()};
    const WiredApart apart;
    // A layout that is made may add others, and move the ones there are.
    while (made_ < laid_.size()) {
        const CountedAfresh counted;
        const Make make = std::exchange(laid_[made_].make, {});
        hgraph::CompiledSubGraph graph = make(wiring);
        // hgraph gives a branch made as it is chosen no more inputs than the
        // `switch_` has. The compiler refuses what would need one.
        if (!graph.captured_inputs.empty() || !graph.external_service_inputs.empty()) {
            throw std::logic_error("hglrt: a layout of a round takes a connection of the graph around");
        }
        laid_[made_++].graph = std::move(graph);
    }
}

const hgraph::CompiledSubGraph& Layouts::graph(std::size_t number) const {
    const auto& graph = laid_.at(number).graph;
    if (!graph) {
        throw std::logic_error("hglrt: a layout of a round is chosen and was not laid out");
    }
    return *graph;
}

std::shared_ptr<Layouts> Layouts::current() {
    if (wired_table == nullptr) {
        throw std::logic_error("hglrt: a call on a round is wired outside its layouts");
    }
    return wired_table;
}

} // namespace detail

Round Round::into(std::size_t bound) {
    return Round{detail::wired_call(WiredCall::layouts, {}, [&] { return std::make_shared<detail::Layouts>(bound); }),
                 true};
}

} // namespace hglrt
