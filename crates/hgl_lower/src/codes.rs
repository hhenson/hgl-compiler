//! The diagnostic codes this stage reports of its own: those of a run's
//! admission (RUN-2, SVC-11), and a fault of its own. The specification's catalogue has no row for
//! one yet (hgl_spec#479), so each is local. Beside them are the catalogued
//! codes that a target fails a dispatch call with, as its plan says (GEN-42).

/// GEN-39f.2, GEN-42: what a run fails with where a dispatch with no block
/// meets a struct that the program does not know
/// ([`Plan::otherwise`](crate::wire::Plan::otherwise)).
pub const IMPL_UNMATCHED: &str = "impl.unmatched";

/// GEN-39g.6, GEN-42: what wiring fails with where the calls on a round ask
/// for more layouts than [`LAYOUTS`](crate::wire::LAYOUTS).
pub const GRAPH_INSTANCE_LIMIT: &str = "graph.instance_limit";

/// Codes of this compiler's own.
pub mod local {
    /// An instance of an interface that is called and not bound (SVC-11
    /// item 7).
    pub const NOT_BOUND: &str = "admission.not_bound";

    /// Two bindings that serve one instance (SVC-11 item 8, SVC-3b
    /// item 6).
    pub const BOUND_TWICE: &str = "admission.bound_twice";

    /// An instance of a channel that two adaptor graphs call (SVC-13
    /// item 4).
    pub const CHANNEL_CALLERS: &str = "admission.channel_callers";

    /// A `max_burst` above the `max_pending` that its channel's binding
    /// writes (SVC-16 item 4).
    pub const BURST_ABOVE_PENDING: &str = "admission.max_burst";

    /// A native adaptor bound in a run written `eval` (SVC-28).
    pub const NATIVE_SIMULATED: &str = "admission.native_simulated";

    /// Adaptors that call in a cycle with a call on it that is of no
    /// `request` (SVC-39 item 4).
    pub const CALL_CYCLE: &str = "admission.call_cycle";

    /// Connections of a run in a cycle that no feedback breaks (SVC-39).
    pub const CONNECTION_CYCLE: &str = "admission.connection_cycle";

    /// A run with a cycle only where a temporal child is ranked as one
    /// node: not written yet, and no failure of admission.
    pub const CHILD_CYCLE: &str = "services.child_cycle";

    /// A `path` that is a constant the compiler does not work out, of a
    /// `bind` or of a call the run reaches (SVC-3 item 2, UNIT-13).
    pub const PATH_UNREAD: &str = "admission.path_unread";

    /// An instance of an interface that may be another of the run, as a
    /// generic value argument is a constant the compiler does not work out
    /// (SVC-3b item 2, UNIT-13): which adaptor serves it is not known.
    pub const ARGUMENTS_UNREAD: &str = "admission.arguments_unread";

    /// A graph or an adaptor that the compiler makes no instance of, and
    /// that may call a service (SVC-11 item 7): what the run calls is not
    /// known.
    pub const GRAPH_UNMADE: &str = "admission.graph_unmade";

    /// What a check before lowering was to reject: a fault of this compiler
    /// ([`RULED_OUT`](crate::reasons::RULED_OUT)).
    pub const COMPILER_FAULT: &str = "compiler.fault";

    /// Every local code of this stage.
    pub const ALL: [&str; 12] = [
        NOT_BOUND,
        BOUND_TWICE,
        CHANNEL_CALLERS,
        BURST_ABOVE_PENDING,
        NATIVE_SIMULATED,
        CALL_CYCLE,
        CONNECTION_CYCLE,
        CHILD_CYCLE,
        PATH_UNREAD,
        ARGUMENTS_UNREAD,
        GRAPH_UNMADE,
        COMPILER_FAULT,
    ];
}
