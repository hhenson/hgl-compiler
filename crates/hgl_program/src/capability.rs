//! The one table of the capabilities: what each is named, the type core
//! gives it, and where an `inject` may name it (TIME-8).
//!
//! Part of the model. [`Injectable::ALL`] is the one list, and
//! [`crate::INJECTABLES`] is a view of it. [`Injectable::verdict`] is a pure
//! question: it reads no program and reports nothing.

use hgl_diagnostics::Category;

use crate::{BUFFER_POOL, RUN_CONFIG, codes};

/// What an `inject` binds (TIME-8): "The injectables are `out`,
/// `logger`, `clock`, `scheduler`, `alarm`, `global_state`,
/// `run_config`, and `buffer_pool`; `inject` names no other." The analyser reads the name
/// once, where it binds it ([`Injectable::of`]); a stage after it reads
/// this kind, and not the name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Injectable {
    /// `out`, the node's result (TIME-7).
    Out,
    /// `logger`.
    Logger,
    /// `clock`.
    Clock,
    /// `scheduler`: wakes the node beside its inputs (CAP-4, TIME-9).
    Scheduler,
    /// `alarm`: wakes the node beside its inputs (CAP-5, TIME-9).
    Alarm,
    /// `global_state`.
    GlobalState,
    /// `run_config` (RUN-6).
    RunConfig,
    /// `buffer_pool`, the run's own (TIME-13).
    BufferPool,
    /// A name `inject` may not name. It is reported where it is bound
    /// (TIME-8) and bound all the same, so that its uses find it.
    Unknown,
}

/// What holds an `inject`, as the rules tell the places apart.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Owner {
    /// A node that is no source (FN-9).
    Node,
    /// A source (SOURCE-1).
    Source,
    /// A graph (FN-9).
    Graph,
    /// An adaptor's body (SVC-10).
    Adaptor,
    /// A `const fn` or an `impl const fn` whose body is HGL (FN-9).
    ValueFunction,
    /// A native const implementation (NATIVE-3).
    NativeValue,
    /// An anonymous function.
    Anonymous {
        /// True for one of kind `fn`, whose body is composed as a graph's
        /// is (FN-17a). False for value code, one in a hook among them.
        composed: bool,
    },
    /// A test that is no integration test (TST-3).
    Test,
    /// An integration test (TST-17).
    IntegrationTest {
        /// True for an `inject` before the test's other statements.
        leading: bool,
    },
    /// An application, before its run statement (UNIT-14).
    Application,
}

/// Whether an owner may inject a capability.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// It may.
    Allowed,
    /// It may not, and this is what the rejection is catalogued as.
    Refused {
        /// The diagnostic's category.
        category: Category,
        /// Its code, one of [`crate::codes`].
        code: &'static str,
        /// The rule that refuses it.
        rule: &'static str,
    },
}

impl Injectable {
    /// Every capability, in the order TIME-8 lists them.
    /// [`Injectable::Unknown`] is none.
    pub const ALL: [Injectable; 8] = [
        Injectable::Out,
        Injectable::Logger,
        Injectable::Clock,
        Injectable::Scheduler,
        Injectable::Alarm,
        Injectable::GlobalState,
        Injectable::RunConfig,
        Injectable::BufferPool,
    ];

    /// The capability named `name`: `Unknown` for a name that is none.
    pub fn of(name: &str) -> Injectable {
        Injectable::ALL
            .into_iter()
            .find(|capability| capability.name() == name)
            .unwrap_or(Injectable::Unknown)
    }

    /// The name an `inject` writes. `Unknown` has none of its own, and
    /// gives a word for messages.
    // `const`, so that `INJECTABLES` can be made from it.
    pub const fn name(self) -> &'static str {
        match self {
            Injectable::Out => "out",
            Injectable::Logger => "logger",
            Injectable::Clock => "clock",
            Injectable::Scheduler => "scheduler",
            Injectable::Alarm => "alarm",
            Injectable::GlobalState => "global_state",
            Injectable::RunConfig => RUN_CONFIG,
            Injectable::BufferPool => BUFFER_POOL,
            Injectable::Unknown => "unknown",
        }
    }

    /// The name of its type, which core declares (TIME-8). `out` is the
    /// node's result, and has none.
    pub fn type_name(self) -> Option<&'static str> {
        match self {
            Injectable::Logger => Some("Logger"),
            Injectable::Clock => Some("Clock"),
            Injectable::Scheduler => Some("Scheduler"),
            Injectable::Alarm => Some("Alarm"),
            Injectable::GlobalState => Some("GlobalState"),
            Injectable::RunConfig => Some("RunConfig"),
            Injectable::BufferPool => Some("BufferPool"),
            Injectable::Out | Injectable::Unknown => None,
        }
    }

    /// True for the capabilities that wake a node beside its inputs, the
    /// scheduler and the alarm (TIME-9).
    pub fn is_timer(self) -> bool {
        matches!(self, Injectable::Scheduler | Injectable::Alarm)
    }

    /// Whether `owner` may inject this capability. What depends on more
    /// than the two is not judged: an `out` with no result (TIME-7), and
    /// `alarm` beside `scheduler` (TIME-8).
    pub fn verdict(self, owner: Owner) -> Verdict {
        use Injectable::{Alarm, GlobalState, Out, RunConfig, Scheduler, Unknown};
        let refused = |category, code, rule| Verdict::Refused {
            category,
            code,
            rule,
        };
        // RUN-6: `run_config` is an application's and an integration
        // test's, and has a code of its own elsewhere.
        let misplaced = refused(Category::Injectable, codes::INJECT_POSITION, "RUN-6");
        match (owner, self) {
            (_, Unknown) => refused(
                Category::Injectable,
                codes::INJECT_UNKNOWN_CAPABILITY,
                "TIME-8",
            ),
            (Owner::NativeValue, _) => {
                refused(Category::Phase, codes::NATIVE_CONST_INJECT, "NATIVE-3")
            }
            (Owner::Anonymous { composed: false }, _) => {
                refused(Category::Phase, codes::NODE_IN_VALUE_FUNCTION, "FN-9")
            }
            (Owner::Anonymous { composed: true }, GlobalState) => Verdict::Allowed,
            (Owner::Anonymous { composed: true }, _) => {
                refused(Category::Phase, codes::NODE_IN_COMPOSITION, "FN-17")
            }
            (Owner::Application, GlobalState | RunConfig)
            | (Owner::IntegrationTest { leading: true }, RunConfig) => Verdict::Allowed,
            (Owner::Application, _) => {
                refused(Category::Phase, codes::APPLICATION_STATEMENT, "UNIT-14")
            }
            (_, RunConfig) => misplaced,
            (Owner::Test | Owner::IntegrationTest { .. }, _) => {
                refused(Category::Phase, codes::TEST_STATEMENT_PHASE, "TST-3")
            }
            (Owner::ValueFunction, _) => {
                refused(Category::Phase, codes::NODE_IN_VALUE_FUNCTION, "FN-9")
            }
            (Owner::Graph | Owner::Adaptor, GlobalState) => Verdict::Allowed,
            (Owner::Graph, _) => refused(Category::Phase, codes::NODE_IN_COMPOSITION, "FN-9"),
            (Owner::Adaptor, _) => refused(Category::Phase, codes::NODE_IN_COMPOSITION, "SVC-10"),
            (Owner::Source, Out | Scheduler | Alarm) => {
                refused(Category::Phase, codes::SOURCE_STATEMENT, "SOURCE-1")
            }
            (Owner::Node | Owner::Source, _) => Verdict::Allowed,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// TIME-8: each name gives its capability back, and the type is the
    /// capability with a capital.
    #[test]
    fn each_capability_is_found_by_its_name_and_has_its_type() {
        for capability in Injectable::ALL {
            assert_eq!(Injectable::of(capability.name()), capability);
        }
        assert_eq!(Injectable::ALL.map(Injectable::name), crate::INJECTABLES);
        for none in ["banana", "unknown", "Logger", ""] {
            assert_eq!(Injectable::of(none), Injectable::Unknown, "{none}");
        }
        assert_eq!(
            Injectable::ALL.map(Injectable::type_name),
            [
                None,
                Some("Logger"),
                Some("Clock"),
                Some("Scheduler"),
                Some("Alarm"),
                Some("GlobalState"),
                Some("RunConfig"),
                Some("BufferPool"),
            ]
        );
        assert_eq!(Injectable::Unknown.type_name(), None);
    }

    /// Every capability against every owner. A row is an owner, and its
    /// columns are [`Injectable::ALL`] and then a name that is none.
    #[test]
    fn every_owner_judges_every_capability() {
        const OK: &str = "";
        const POSITION: &str = "injectable/inject.position RUN-6";
        const UNKNOWN: &str = "injectable/inject.unknown_capability TIME-8";
        const GRAPH: &str = "phase/node.in_composition FN-9";
        const ADAPTOR: &str = "phase/node.in_composition SVC-10";
        const COMPOSED: &str = "phase/node.in_composition FN-17";
        const SOURCE: &str = "phase/source.statement SOURCE-1";
        const VALUE: &str = "phase/node.in_value_function FN-9";
        const NATIVE: &str = "phase/native.const_inject NATIVE-3";
        const TEST: &str = "phase/test.statement_phase TST-3";
        const APPLIED: &str = "phase/application.statement UNIT-14";
        let all = |said: &'static str| [said; 8];
        // `out`, `logger`, `clock`, `scheduler`, `alarm`, `global_state`,
        // `run_config`, `buffer_pool`.
        let composition =
            |said: &'static str, run: &'static str| [said, said, said, said, said, OK, run, said];
        let test = |run: &'static str| [TEST, TEST, TEST, TEST, TEST, TEST, run, TEST];
        let table = [
            (Owner::Node, [OK, OK, OK, OK, OK, OK, POSITION, OK]),
            (
                Owner::Source,
                [SOURCE, OK, OK, SOURCE, SOURCE, OK, POSITION, OK],
            ),
            (Owner::Graph, composition(GRAPH, POSITION)),
            (Owner::Adaptor, composition(ADAPTOR, POSITION)),
            (
                Owner::ValueFunction,
                [VALUE, VALUE, VALUE, VALUE, VALUE, VALUE, POSITION, VALUE],
            ),
            (Owner::NativeValue, all(NATIVE)),
            (Owner::Anonymous { composed: false }, all(VALUE)),
            (
                Owner::Anonymous { composed: true },
                composition(COMPOSED, COMPOSED),
            ),
            (Owner::Test, test(POSITION)),
            (Owner::IntegrationTest { leading: false }, test(POSITION)),
            (Owner::IntegrationTest { leading: true }, test(OK)),
            (
                Owner::Application,
                [APPLIED, APPLIED, APPLIED, APPLIED, APPLIED, OK, OK, APPLIED],
            ),
        ];
        let said = |capability: Injectable, owner| match capability.verdict(owner) {
            Verdict::Allowed => String::new(),
            Verdict::Refused {
                category,
                code,
                rule,
            } => format!("{}/{code} {rule}", category.as_str()),
        };
        for (owner, row) in table {
            let found = Injectable::ALL.map(|capability| said(capability, owner));
            assert_eq!(found, row, "{owner:?}");
            assert_eq!(said(Injectable::Unknown, owner), UNKNOWN, "{owner:?}");
        }
    }
}
