//! The limits of the analysis, in one table, and the figures that only tune it.
//!
//! Part of the ground layer: every pass reads its limits from here, through
//! [`Program::limits`](crate::Program::limits) where it has a program. A
//! limit decides whether a program is accepted, so each has a name, a default
//! and a report. A figure of [`Tuning`] changes what the analysis costs and
//! never what it says.
//!
//! [`TABLE`] holds the limits that this crate reads. Those of `hgl_analyser`
//! still stand beside their checks, and come here as each moves (#5537).

use hgl_diagnostics::{Category, Code, Diagnostic, Diagnostics, Location};

use crate::codes;

/// A limit of the analysis. Its position is that of its row in [`TABLE`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Limit {
    /// The most instances of one generic declaration that one call is
    /// followed to ([`crate::INSTANCES`]).
    Instances,
    /// The most a type may weigh ([`crate::WEIGHT`]).
    TypeWeight,
    /// How long an instance's generic arguments may be, written out
    /// ([`crate::instance_set::bounded_instance_key`]).
    ArgumentText,
    /// How deep a type in an instance's generic arguments may nest
    /// ([`crate::instance_set::bounded_instance_key`]).
    TypeNesting,
    /// The witness paths one call may try, in all its groups together (GEN-10b).
    WitnessPaths,
    /// The origins kept for the other readings of one expression (GEN-14),
    /// before what its length adds.
    ChoiceOrigins,
    /// The origins that each written node of the expression adds to
    /// [`Limit::ChoiceOrigins`].
    ChoiceOriginsPerNode,
    /// The nodes visited for the other readings of one expression (GEN-14),
    /// before what its length adds.
    ChoiceVisits,
}

impl Limit {
    /// How many limits there are: the last variant's position and one.
    pub const COUNT: usize = Limit::ChoiceVisits as usize + 1;

    /// The row of this limit.
    pub fn row(self) -> &'static Row {
        &TABLE[self as usize]
    }
}

/// What becomes of a program that meets a limit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WhenMet {
    /// It is rejected.
    Reject,
    /// It is warned of, where the check can only warn.
    Warn,
}

/// One limit: its name, its default and its report.
#[derive(Debug)]
pub struct Row {
    /// The limit.
    pub limit: Limit,
    /// Its name, as a report and the documentation write it.
    pub name: &'static str,
    /// Its value where nothing sets another.
    pub default: u64,
    /// Whether meeting it is an error or a warning.
    pub when_met: WhenMet,
    /// The code of the report.
    pub code: Code,
    /// The specification rule the report cites.
    pub rule: &'static str,
    /// What is past the limit, as the report begins.
    pub says: &'static str,
}

/// Every limit, in the order of [`Limit`]. The table in
/// `docs/architecture/analyser.md` is the same one; a test compares them.
// A `static` has one address, so reading a row copies nothing.
pub static TABLE: [Row; Limit::COUNT] = [
    Row {
        limit: Limit::Instances,
        name: "instances",
        default: 4096,
        when_met: WhenMet::Reject,
        code: Code::Catalogued(codes::INSTANCE_LIMIT),
        rule: "GEN-13",
        says: "one call makes too many instances of one declaration",
    },
    Row {
        limit: Limit::TypeWeight,
        name: "type-weight",
        default: 10_000,
        when_met: WhenMet::Reject,
        code: Code::Catalogued(codes::INSTANCE_LIMIT),
        rule: "GEN-13",
        says: "a type has too many types inside it",
    },
    Row {
        limit: Limit::ArgumentText,
        name: "argument-text",
        default: 1 << 16,
        when_met: WhenMet::Reject,
        code: Code::Catalogued(codes::INSTANCE_LIMIT),
        rule: "GEN-13",
        says: "the generic arguments of an instance are too long written out",
    },
    Row {
        limit: Limit::TypeNesting,
        name: "type-nesting",
        default: 256,
        when_met: WhenMet::Reject,
        code: Code::Catalogued(codes::INSTANCE_LIMIT),
        rule: "GEN-13",
        says: "a type in the generic arguments of an instance nests too deep",
    },
    Row {
        limit: Limit::WitnessPaths,
        name: "witness-paths",
        default: 65_536,
        when_met: WhenMet::Reject,
        code: Code::Catalogued(codes::GENERIC_UNRESOLVED),
        rule: "GEN-10b",
        says: "one call tries too many types for what its `requires` asks to exist",
    },
    Row {
        limit: Limit::ChoiceOrigins,
        name: "choice-origins",
        default: 10_000,
        when_met: WhenMet::Reject,
        code: Code::Local(codes::local::CHOICE_LIMIT),
        rule: "GEN-14",
        says: "the generic and comparison readings of one expression keep too many nodes",
    },
    Row {
        limit: Limit::ChoiceOriginsPerNode,
        name: "choice-origins-per-node",
        default: 16,
        when_met: WhenMet::Reject,
        code: Code::Local(codes::local::CHOICE_LIMIT),
        rule: "GEN-14",
        says: "the generic and comparison readings of one expression keep too many nodes for its length",
    },
    Row {
        limit: Limit::ChoiceVisits,
        name: "choice-visits",
        default: 10_000,
        when_met: WhenMet::Reject,
        code: Code::Local(codes::local::CHOICE_LIMIT),
        rule: "GEN-14",
        says: "the generic and comparison readings of one expression visit too many nodes",
    },
];

/// The value of every limit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Limits([u64; Limit::COUNT]);

impl Limits {
    /// Each limit at the default of its row.
    pub const DEFAULT: Limits = {
        let mut values = [0; Limit::COUNT];
        let mut index = 0;
        // A constant is worked out by the compiler, which runs no `for`.
        while index < Limit::COUNT {
            // A row out of its place does not compile.
            assert!(TABLE[index].limit as usize == index);
            values[index] = TABLE[index].default;
            index += 1;
        }
        Limits(values)
    };

    /// The value of `limit`, for a count of things in memory. One past what
    /// this host can count is as much as it can count, so that it still
    /// admits whatever [`Limits::budget`] does.
    pub const fn of(&self, limit: Limit) -> usize {
        // Nothing is cut: the value is no more than `usize::MAX`.
        at_most(self.0[limit as usize], usize::MAX as u64) as usize
    }

    /// The value of `limit` as it was set, for a report.
    pub const fn value(&self, limit: Limit) -> u64 {
        self.0[limit as usize]
    }

    /// These limits with `limit` at `value`.
    pub fn with(mut self, limit: Limit, value: u64) -> Limits {
        self.0[limit as usize] = value;
        self
    }

    /// The limit called `name`.
    pub fn named(name: &str) -> Option<Limit> {
        TABLE.iter().find(|row| row.name == name).map(|r| r.limit)
    }

    /// The whole of `limit`, to spend.
    pub fn budget(&self, limit: Limit) -> Budget {
        Budget {
            limit,
            left: self.0[limit as usize],
        }
    }
}

/// `value`, or `most` where it is more. `Ord::min` does not run in a constant.
const fn at_most(value: u64, most: u64) -> u64 {
    if value < most { value } else { most }
}

impl Default for Limits {
    fn default() -> Limits {
        Limits::DEFAULT
    }
}

/// What is left of a limit that a piece of work spends as it goes.
#[derive(Debug)]
pub struct Budget {
    limit: Limit,
    left: u64,
}

impl Budget {
    /// This budget with `more` to spend, where a limit grows with what is
    /// written.
    pub fn and(mut self, more: u64) -> Budget {
        self.left = self.left.saturating_add(more);
        self
    }

    /// Takes `count`, or says that the limit is met where less is left.
    pub fn spend(&mut self, count: u64) -> Result<(), Met> {
        match self.left.checked_sub(count) {
            Some(left) => {
                self.left = left;
                Ok(())
            }
            None => Err(Met(self.limit)),
        }
    }
}

/// The one signal that a limit is met, for the caller to report or pass up.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[must_use = "a limit that is met is reported or passed up"]
pub struct Met(pub Limit);

impl Met {
    /// Reports the limit at `at`, once for a limit and a place.
    pub fn report(self, at: Location, limits: &Limits, to: &mut Diagnostics) {
        let row = self.0.row();
        let value = limits.value(self.0);
        let message = format!("{}: the limit `{}` is {value}", row.says, row.name);
        let (code, category) = (row.code.clone(), Category::Type);
        let report = match row.when_met {
            WhenMet::Reject => Diagnostic::error(category, code, at, message),
            WhenMet::Warn => Diagnostic::warning(category, code, at, message),
        };
        let told = |earlier: &Diagnostic| {
            earlier.primary == at
                && earlier.code == report.code
                && earlier.message == report.message
        };
        if !to.as_slice().iter().any(told) {
            to.emit(report.with_rule(row.rule));
        }
    }
}

/// The figures that change what the analysis costs, and no result.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Tuning {
    /// The stack, in bytes, that must be left before a walk goes deeper.
    /// With less, it takes more first ([`grow_stack`]).
    pub stack_red_zone: usize,
    /// How much more stack, in bytes, a walk takes at a time.
    pub stack_growth: usize,
    /// The stack, in bytes, for a program with no nesting
    /// ([`crate::stack_size`]).
    pub stack_base: usize,
    /// The stack, in bytes, for each level of nesting the parser admits.
    pub stack_per_nesting: usize,
    /// The stack, in bytes, for each level of tree depth the parser admits.
    pub stack_per_depth: usize,
    /// An owner of at most this many nodes has every lookup compared with a
    /// scan of its syntax, when a debug build verifies the body tree.
    pub verify_all: usize,
    /// How many lookups are compared so for a larger owner.
    pub verify_sample: usize,
}

impl Tuning {
    /// The figures used where nothing sets others.
    pub const DEFAULT: Tuning = Tuning {
        stack_red_zone: 128 * 1024,
        stack_growth: 4 * 1024 * 1024,
        stack_base: 1024 * 1024,
        stack_per_nesting: 32 * 1024,
        stack_per_depth: 16 * 1024,
        verify_all: 256,
        verify_sample: 64,
    };
}

impl Default for Tuning {
    fn default() -> Tuning {
        Tuning::DEFAULT
    }
}

/// Runs `work`, on more stack where little is left. A walk that calls itself
/// for what is nested goes through this at each level.
#[inline]
pub fn grow_stack<T>(tuning: &Tuning, work: impl FnOnce() -> T) -> T {
    stacker::maybe_grow(tuning.stack_red_zone, tuning.stack_growth, work)
}

#[cfg(test)]
mod tests {
    use hgl_source::{SourceMap, Span};

    use super::*;
    use crate::program::WitnessPaths;

    /// The documented table is [`TABLE`], row by row.
    #[test]
    fn the_documented_table_is_this_one() {
        let page = include_str!("../../../docs/architecture/analyser.md");
        let (_, section) = page.split_once("\n## Limits\n").expect("the section");
        let documented: Vec<&str> = section
            .lines()
            .skip_while(|line| !line.starts_with("| ---"))
            .skip(1)
            .take_while(|line| line.starts_with('|'))
            .collect();
        let rows: Vec<String> = TABLE
            .iter()
            .map(|row| {
                let when_met = match row.when_met {
                    WhenMet::Reject => "error",
                    WhenMet::Warn => "warning",
                };
                let (name, default, code) = (row.name, row.default, row.code.as_str());
                let (rule, says) = (row.rule, row.says);
                format!("| `{name}` | {default} | {when_met} | `{code}` | {rule} | {says} |")
            })
            .collect();
        assert_eq!(documented, rows);
    }

    #[test]
    fn a_name_finds_its_one_limit() {
        for row in &TABLE {
            assert_eq!(Limits::named(row.name), Some(row.limit));
            assert_eq!(Limits::DEFAULT.of(row.limit) as u64, row.default);
        }
        assert_eq!(Limits::named("instance"), None);
    }

    #[test]
    fn a_limit_is_set_alone_and_spent_to_its_end() {
        let limits = Limits::DEFAULT.with(Limit::ChoiceVisits, 2);
        assert_eq!(limits.of(Limit::ChoiceOrigins), 10_000);
        let mut left = limits.budget(Limit::ChoiceVisits).and(1);
        assert_eq!(left.spend(3), Ok(()));
        assert_eq!(left.spend(0), Ok(()));
        assert_eq!(left.spend(1), Err(Met(Limit::ChoiceVisits)));
    }

    /// A 32-bit host counts to less than a limit may be. The limit is then
    /// all that it counts to, and never the low half of the value.
    #[test]
    fn a_limit_past_what_the_host_counts_is_not_cut() {
        let narrow = u64::from(u32::MAX);
        assert_eq!(at_most(1 << 32, narrow), narrow);
        assert_eq!(at_most(narrow, narrow), narrow);
        assert_eq!(at_most(2, narrow), 2);
        // GEN-10b: on a host of any width the first path is allowed.
        let program = crate::Program {
            limits: Limits::DEFAULT.with(Limit::WitnessPaths, 1 << 32),
            ..Default::default()
        };
        assert!(program.limits.budget(Limit::WitnessPaths).spend(1).is_ok());
        let _call = crate::program::WitnessAllowance::enter(&program);
        assert!(program.start_witness_path());
        let left = Some(WitnessPaths::Left((1 << 32) - 1));
        assert_eq!(program.witness_paths(), left);
    }

    /// GEN-10b: no path of the greatest allowance is kept back.
    #[test]
    fn the_greatest_witness_allowance_is_whole() {
        let program = crate::Program {
            limits: Limits::DEFAULT.with(Limit::WitnessPaths, u64::MAX),
            ..Default::default()
        };
        let _call = crate::program::WitnessAllowance::enter(&program);
        assert_eq!(program.witness_paths(), Some(WitnessPaths::Left(u64::MAX)));
    }

    /// GEN-10b: a search takes its limit from the program.
    #[test]
    fn a_program_gives_its_limit_to_a_witness_search() {
        let program = crate::Program {
            limits: Limits::DEFAULT.with(Limit::WitnessPaths, 2),
            ..Default::default()
        };
        let _call = crate::program::WitnessAllowance::enter(&program);
        let tried = [(); 3].map(|()| program.start_witness_path());
        assert_eq!(tried, [true, true, false]);
    }

    #[test]
    fn a_limit_is_reported_once_at_a_place() {
        let mut sources = SourceMap::new();
        let file = sources.add("m.hgl", "module m\n").unwrap();
        let at = |end| Location::new(file, Span::new(0, end));
        let limits = Limits::DEFAULT.with(Limit::Instances, 2);
        let mut diagnostics = Diagnostics::new();
        for (limit, end) in [
            (Limit::Instances, 1),
            (Limit::Instances, 1),
            (Limit::TypeWeight, 1),
            (Limit::Instances, 2),
        ] {
            Met(limit).report(at(end), &limits, &mut diagnostics);
        }
        assert_eq!(diagnostics.len(), 3);
        let first = &diagnostics.as_slice()[0];
        assert_eq!(
            first.message,
            "one call makes too many instances of one declaration: the limit `instances` is 2"
        );
        // No command sets a limit yet, so the report advises none.
        assert!(first.notes.is_empty());
        assert_eq!(first.rule, Some("GEN-13"));
    }
}
