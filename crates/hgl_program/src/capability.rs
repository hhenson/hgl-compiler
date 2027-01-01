//! The one table of the capabilities: what each is named, the type core
//! gives it, and where an `inject` may name it (TIME-8).
//!
//! Part of the model. [`Injectable::ALL`] is the one list, and
//! [`crate::INJECTABLES`] is a view of it. [`Injectable::verdict`] is a pure
//! question: it reads no program and reports nothing.

use hgl_diagnostics::{Category, Code};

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
    /// A node that is no source (FN-9), a native contract with `when;`
    /// among them (NATIVE-3).
    Node,
    /// A source (SOURCE-1).
    Source,
    /// A graph whose body is HGL (FN-9).
    Graph,
    /// A native temporal contract with no `when;`, which is a graph
    /// whatever it injects (NATIVE-3).
    NativeGraph,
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

/// Whether an owner may inject a capability: the answer for that one name,
/// and not for the `inject` statement, which may list several.
///
/// The reports of a statement are its caller's to make from the verdicts of
/// its names. A refusal by phase is one report for the statement, however
/// many of its names it refuses, but for an application's, which is one for
/// each name. `inject.position` and `inject.unknown_capability` are one for
/// each name too, at the name. The order of the reports is the caller's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    /// It may.
    Allowed,
    /// The `inject` makes the body a node's, so what holds it is no graph
    /// (FN-2). It is no rejection: [`Owner::Node`] judges it.
    MakesNode,
    /// It may not: each rule that refuses this name, and at least one. Their
    /// order says nothing of the order of the reports.
    Refused(Vec<Refusal>),
}

/// What one rejection of an `inject` is catalogued as.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refusal {
    /// The diagnostic's category.
    pub category: Category,
    /// Its code, one of [`crate::codes`]: local where the catalogue has none.
    pub code: Code,
    /// The rule that refuses it.
    pub rule: &'static str,
}

impl Refusal {
    /// A refusal by phase, the category of all but two.
    const fn phase(code: &'static str, rule: &'static str) -> Refusal {
        Refusal {
            category: Category::Phase,
            code: Code::Catalogued(code),
            rule,
        }
    }

    /// NATIVE-3: a contract with no `when;` is a graph, and injects no
    /// node's capability.
    const WITHOUT_WHEN: Refusal = Refusal {
        category: Category::Phase,
        code: Code::Local(codes::local::NATIVE_INJECT_WITHOUT_WHEN),
        rule: "NATIVE-3",
    };

    /// TIME-8: "`inject` names no other."
    const UNKNOWN: Refusal = Refusal {
        category: Category::Injectable,
        code: Code::Catalogued(codes::INJECT_UNKNOWN_CAPABILITY),
        rule: "TIME-8",
    };

    /// RUN-6: `run_config` is an application's and an integration test's.
    const POSITION: Refusal = Refusal {
        category: Category::Injectable,
        code: Code::Catalogued(codes::INJECT_POSITION),
        rule: "RUN-6",
    };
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

    /// Whether `owner` may inject this capability, judged alone
    /// ([`Verdict`]). What depends on more
    /// than the two is not judged: an `out` with no result (TIME-7), and
    /// `alarm` beside `scheduler` (TIME-8).
    pub fn verdict(self, owner: Owner) -> Verdict {
        use Injectable::{Alarm, BufferPool, GlobalState, Out, RunConfig, Scheduler, Unknown};
        let refused = |refusal| Verdict::Refused(vec![refusal]);
        let in_value = Refusal::phase(codes::NODE_IN_VALUE_FUNCTION, "FN-9");
        let judged = match (owner, self) {
            // NATIVE-3 refuses each `inject`, and RUN-6 the name besides.
            (Owner::NativeValue, _) => {
                let mut refusals = vec![Refusal::phase(codes::NATIVE_CONST_INJECT, "NATIVE-3")];
                if self == RunConfig {
                    refusals.push(Refusal::POSITION);
                }
                Verdict::Refused(refusals)
            }
            (Owner::Anonymous { composed: false }, _) => refused(in_value),
            (Owner::Anonymous { composed: true }, GlobalState) => Verdict::Allowed,
            (Owner::Anonymous { composed: true }, _) => {
                refused(Refusal::phase(codes::NODE_IN_COMPOSITION, "FN-17"))
            }
            (Owner::Application, GlobalState | RunConfig)
            | (Owner::IntegrationTest { leading: true }, RunConfig) => Verdict::Allowed,
            (Owner::Application, _) => {
                refused(Refusal::phase(codes::APPLICATION_STATEMENT, "UNIT-14"))
            }
            (_, RunConfig) => refused(Refusal::POSITION),
            (Owner::Test | Owner::IntegrationTest { .. }, _) => {
                refused(Refusal::phase(codes::TEST_STATEMENT_PHASE, "TST-3"))
            }
            (Owner::ValueFunction, _) => refused(in_value),
            (Owner::Graph | Owner::Adaptor, GlobalState) => Verdict::Allowed,
            (Owner::Graph, _) => Verdict::MakesNode,
            // A name that is no capability asks for no `when;`.
            (Owner::NativeGraph, GlobalState | Unknown) => Verdict::Allowed,
            (Owner::NativeGraph, _) => refused(Refusal::WITHOUT_WHEN),
            (Owner::Adaptor, _) => refused(Refusal::phase(codes::NODE_IN_COMPOSITION, "SVC-10")),
            (Owner::Source, Out | Scheduler | Alarm) => {
                refused(Refusal::phase(codes::SOURCE_STATEMENT, "SOURCE-1"))
            }
            // No source reads a pool, so it injects none. The code is the one
            // SOURCE-1 gives for the others that a source does not inject.
            (Owner::Source, BufferPool) => {
                refused(Refusal::phase(codes::SOURCE_STATEMENT, "TIME-13"))
            }
            (Owner::Node | Owner::Source, _) => Verdict::Allowed,
        };
        // A name that is no capability is refused as such wherever it is
        // written, and then by an owner that refuses any `inject` of it.
        match (self, judged) {
            (Unknown, Verdict::Refused(mut refusals)) => {
                refusals.insert(0, Refusal::UNKNOWN);
                Verdict::Refused(refusals)
            }
            (Unknown, _) => refused(Refusal::UNKNOWN),
            (_, judged) => judged,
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
    /// columns are [`Injectable::ALL`].
    #[test]
    fn every_owner_judges_every_capability() {
        const OK: &str = "";
        const NODE: &str = "makes a node";
        const POSITION: &str = "injectable/inject.position RUN-6";
        const UNKNOWN: &str = "injectable/inject.unknown_capability TIME-8";
        const ADAPTOR: &str = "phase/node.in_composition SVC-10";
        const COMPOSED: &str = "phase/node.in_composition FN-17";
        const SOURCE: &str = "phase/source.statement SOURCE-1";
        const POOL: &str = "phase/source.statement TIME-13";
        const VALUE: &str = "phase/node.in_value_function FN-9";
        const NATIVE: &str = "phase/native.const_inject NATIVE-3";
        const WHEN: &str = "local:phase/native.inject_without_when NATIVE-3";
        const TEST: &str = "phase/test.statement_phase TST-3";
        const APPLIED: &str = "phase/application.statement UNIT-14";
        // An owner that says one thing of each capability but `global_state`
        // and `run_config`.
        let row = |other: &str, store: &str, run: &str| {
            [other, other, other, other, other, store, run, other].map(str::to_string)
        };
        let both = format!("{NATIVE}, {POSITION}");
        // Each owner, its row, and what it says of a name that is none beside
        // `inject.unknown_capability`.
        let table = [
            (Owner::Node, row(OK, OK, POSITION), OK),
            (
                Owner::Source,
                [SOURCE, OK, OK, SOURCE, SOURCE, OK, POSITION, POOL].map(str::to_string),
                OK,
            ),
            (Owner::Graph, row(NODE, OK, POSITION), OK),
            (Owner::NativeGraph, row(WHEN, OK, POSITION), OK),
            (Owner::Adaptor, row(ADAPTOR, OK, POSITION), ADAPTOR),
            (Owner::ValueFunction, row(VALUE, VALUE, POSITION), VALUE),
            (Owner::NativeValue, row(NATIVE, NATIVE, &both), NATIVE),
            (
                Owner::Anonymous { composed: false },
                row(VALUE, VALUE, VALUE),
                VALUE,
            ),
            (
                Owner::Anonymous { composed: true },
                row(COMPOSED, OK, COMPOSED),
                COMPOSED,
            ),
            (Owner::Test, row(TEST, TEST, POSITION), TEST),
            (
                Owner::IntegrationTest { leading: false },
                row(TEST, TEST, POSITION),
                TEST,
            ),
            (
                Owner::IntegrationTest { leading: true },
                row(TEST, TEST, OK),
                TEST,
            ),
            (Owner::Application, row(APPLIED, OK, OK), APPLIED),
        ];
        let said = |capability: Injectable, owner| match capability.verdict(owner) {
            Verdict::Allowed => String::new(),
            Verdict::MakesNode => NODE.to_string(),
            Verdict::Refused(refusals) => {
                let told = refusals.iter().map(|refusal| {
                    let category = refusal.category.as_str();
                    let origin = match refusal.code.is_catalogued() {
                        true => "",
                        false => "local:",
                    };
                    let code = refusal.code.as_str();
                    format!("{origin}{category}/{code} {}", refusal.rule)
                });
                told.collect::<Vec<_>>().join(", ")
            }
        };
        for (owner, row, unknown) in table {
            let found = Injectable::ALL.map(|capability| said(capability, owner));
            assert_eq!(found, row, "{owner:?}");
            let unknown = match unknown {
                OK => UNKNOWN.to_string(),
                besides => format!("{UNKNOWN}, {besides}"),
            };
            assert_eq!(said(Injectable::Unknown, owner), unknown, "{owner:?}");
        }
    }
}
