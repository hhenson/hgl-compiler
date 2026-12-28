//! Integration tests for graphs in the analyser.

mod common;

mod admission_and_scheduling;
mod application_candidates;
mod applications;
mod atomic_constants;
mod atomic_null_tests;
mod capabilities;
mod children;
mod deltas;
mod endpoint_hooks;
mod endpoints;
mod engine_time;
mod evals;
mod graphs;
mod native_implementation_phases;
mod nodes;
mod own_tick;
mod phases;
mod recursive_graphs;
mod scheduled_admission;
mod scheduler_and_alarm;
mod signal_arguments;
mod signal_options;
mod signal_positions;
mod sources;
mod temporal_bodies;
mod temporal_rules;
mod test_bodies;
mod test_helpers;
mod timed_trace_order;
mod window_generics;
mod window_reads;
mod window_values;
mod windows;
mod writes_after_invalidate;
