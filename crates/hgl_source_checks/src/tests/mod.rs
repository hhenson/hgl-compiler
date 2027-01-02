//! The checks, a module for each group. They are in a folder `tests`, so their
//! files have the line limit of tests ([`crate::file_length`]).

mod analyser_layers;
mod build_order;
mod cli_targets;
mod format_dependencies;
mod hgraph_boundary;
mod net_layers;
mod rust_boundary;
