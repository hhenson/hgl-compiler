// libhglrt, the C++ runtime library of the HGL compiler's hgraph target: the one
// header the generated code includes.
//
// The library holds what the generated code calls and hgraph does not have:
// core's native declarations written in C++ (scalar.h, temporal.h, text.h,
// conversions.h, tenors.h, lists.h, collection_operations.h, slices.h, endpoints.h, capabilities.h, output.h), HGL's failures
// (failure.h), the bound on graph calls wired one inside another
// (composing.h), a child graph given a connection assembled from others
// (boundary.h), a capture and the temporal values of errors and results
// (capture.h), sets, dictionaries and what a struct tells the library
// (collections.h), the order of two values of an abstract struct
// (parent_order.h), the temporal forms of a nullable scalar (nullables.h), of
// a struct and a tuple (structs.h), of a set and a dictionary (keyed.h), of
// a list (list_endpoints.h) and of a nullable of these three
// (nullable_collections.h), what an evaluation holds of a result with parts
// (part_writes.h),
// the reads checked when they run (checked.h), constants and sources
// (sources.h) with the coroutine type of a source's body (generator.h), what
// tells a node's wakes apart and what a source's body is lent (timing.h),
// windows (windows.h), whether an input holds what a lifted call reads
// (admitted.h), what a `ref` parameter designates (references.h), the
// branches control flow over a connection wires where the language gives
// none (control.h), the graphs that the calls on a round of a dispatch choose
// (rounds.h), the run of an application
// (application.h), the description of a type that a generic native function is
// given (described.h), the buffer pools of a run (run_pools.h, buffer_pool.h),
// and core's `channel_status` (connector.h), an enum that a module may name though
// it has no channel. It is built on hgraph's runtime and wiring libraries alone:
// nothing of hgraph's standard library is used (docs/hgraph-target.md).
#pragma once

#include <hglrt/admitted.h>
#include <hglrt/any.h>
#include <hglrt/application.h>
#include <hglrt/boundary.h>
#include <hglrt/buffer_pool.h>
#include <hglrt/capabilities.h>
#include <hglrt/capture.h>
#include <hglrt/checked.h>
#include <hglrt/collection_operations.h>
#include <hglrt/collections.h>
#include <hglrt/composing.h>
#include <hglrt/connector.h>
#include <hglrt/control.h>
#include <hglrt/conversions.h>
#include <hglrt/described.h>
#include <hglrt/endpoints.h>
#include <hglrt/failure.h>
#include <hglrt/generator.h>
#include <hglrt/given.h>
#include <hglrt/given_branches.h>
#include <hglrt/given_children.h>
#include <hglrt/keyed.h>
#include <hglrt/key_forwards.h>
#include <hglrt/key_parts.h>
#include <hglrt/key_sets.h>
#include <hglrt/key_ticks.h>
#include <hglrt/list_endpoints.h>
#include <hglrt/lists.h>
#include <hglrt/made.h>
#include <hglrt/nullable_collections.h>
#include <hglrt/nullables.h>
#include <hglrt/ordered_reduce.h>
#include <hglrt/output.h>
#include <hglrt/parent_order.h>
#include <hglrt/part_writes.h>
#include <hglrt/references.h>
#include <hglrt/rounds.h>
#include <hglrt/run_pools.h>
#include <hglrt/scalar.h>
#include <hglrt/service_ids.h>
#include <hglrt/slices.h>
#include <hglrt/sources.h>
#include <hglrt/struct_tests.h>
#include <hglrt/structs.h>
#include <hglrt/temporal.h>
#include <hglrt/tenors.h>
#include <hglrt/text.h>
#include <hglrt/timing.h>
#include <hglrt/values.h>
#include <hglrt/windows.h>
