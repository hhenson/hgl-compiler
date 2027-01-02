//! The switched modes, read positions and probes used by the typing pass.

use crate::body::Site;
use hgl_diagnostics::Location;
use std::rc::Rc;

use super::place::Place;
use crate::hir::{Hook, ValueCategory};
use crate::types::Type;

/// What the values at some places are taken to be in a trial of an
/// instance's selection (GEN-7e).
pub(super) type Supposed = Rc<[(Location, ValueCategory)]>;

/// The declaration whose initializer is being read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Initializer {
    /// A node or source `state` declaration (TIME-5).
    State,
    /// A node `cache` declaration (TIME-1).
    Cache,
}

/// A place that takes a capture whole (ERR-7).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum CapturePlace {
    /// The initializer of a `let` that writes no type, or a statement that
    /// drops the call: only the `capture(...)` itself stands here.
    Call(Location),
    /// What a field is read from: the call, or the name a `let` gave it.
    Projected(Location),
}

impl CapturePlace {
    pub(super) fn at(self) -> Location {
        match self {
            Self::Call(at) | Self::Projected(at) => at,
        }
    }
}

/// The modes a reader carries through a body and its nested readings.
/// Other files read them through accessors, hold one for a time as a
/// [`Position`], or set what a read begins with by a method named for it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Modes {
    /// GEN-8c: parts of a generic argument checked only for their types.
    skipped: Option<Rc<[Location]>>,
    /// TIME-7: only the expression directly published can pass on an input.
    relay: Option<Rc<(Location, Type)>>,
    /// In composition, temporal parameters are connections (FN-3).
    graph: bool,
    /// A generic value argument or a `switch` label: it must be a compile-time
    /// constant, which is no composition wherever it stands (FN-7, UNIT-13).
    compile_time: bool,
    /// Value code selecting among all operator candidates (GEN-5, TST-3, UNIT-14).
    value_code: bool,
    /// The statements of a source that can yield (SOURCE-1).
    generating: bool,

    /// The current node hook or the start context of an application store.
    hook: Option<Hook>,
    /// The condition of a `when`, whose `&&`, `||` and `!` are the
    /// language's own forms (TIME-3).
    header: bool,
    /// The current node or source initializer.
    initializer: Option<Initializer>,
    /// The pending call of an `eval`. The call consumes this before reading its arguments (TST-5).
    evaluating: bool,
    /// The cold operand of `type(...)` asks for declared types (TYPE-18).
    type_query: bool,
    /// A query in a hook sees its payload types without reading endpoints (TYPE-18).
    query_payload: bool,
    /// Result tails of a dictionary entry with partial tuple context (EXPR-9, CTRL-10).
    inferred_tuple: Option<Rc<[Location]>>,
    /// Inferred list reads whose context must come from the original place.
    inferred_list_holes: Option<(Rc<[Location]>, bool)>,
    /// The root of a child endpoint being named, such as `parts` in `valid(parts[1])` (TIME-9).
    naming: Option<Location>,
    /// The place read to diagnose a value given to a `ref` result (FN-16).
    designating: Option<Location>,
    /// The outer projection of a plain assignment (GEN-20e).
    writing_member: Option<Location>,
    /// The outer projection of a compound assignment, read and assigned (GEN-20d).
    changing_member: Option<Location>,
    /// The call read for a parameter of a value function in composition: what
    /// it gives is passed as lifting passes it (FN-12, GEN-5c condition 6).
    lifted_call: Option<Location>,
    /// The inferred initializer holding a child without reading its payload (ERR-14).
    binding_child: Option<Location>,
    /// Where an anonymous function stands that is not reported as a value:
    /// an operand whose place is not known (FN-7, FN-17).
    holding_function: Option<Location>,
    /// Where a capture may stand whole (ERR-7).
    holding_capture: Option<CapturePlace>,
    /// The argument of `capture` that names the callable, omitted from its argument list (ERR-7).
    callable: Option<Site>,
    /// An `expect` line's condition, which is no hook (FN-20): a `ref`
    /// parameter of a node has no value to read there.
    expecting: bool,
    /// Depth of blocks and conditionals whose results are used (SOURCE-4).
    valued: u32,

    /// Suppresses nested scalar-flow retries during a Boolean category probe (EXPR-6).
    probing_logic: bool,
    /// Reads a parameter or local as a member of its stated membership (GEN-3, GEN-7).
    trying_member: bool,
    /// What the values at these places are taken to be while a call selects as
    /// an instance would (GEN-7e).
    supposed: Option<Supposed>,
    /// Reads dependencies from both arms of a parameter default (UNIT-8).
    lexical_default_dependencies: bool,
    /// Reads the defaults of a declaration's parameters, which are no part
    /// of its body (GEN-7).
    default: bool,
    /// Private selection read of a partially known generic default (GEN-7).
    reporting_default_slots: bool,
    /// Reads a named callback whose structural part check waits (OPS-2):
    /// under a candidate's template to rank the candidates (GEN-5), where
    /// the selected candidate's callback is checked; or against a
    /// reflected template before the call's shared packs settle (GEN-17),
    /// where it is checked once they have, if the call reported nothing.
    defer_parts: bool,
    /// Reads a function parameter whose type names a pack as the function
    /// that the instance is given there (FN-17, GEN-17).
    given_functions: bool,
    /// Reads a branch that is left to the instances for what the types of its
    /// tests of a value name (EXPR-34, GEN-7j).
    naming_tests: bool,
    /// Reads an argument of a call that waits for a pack only for its type:
    /// it judges no test and no branch for the instances (EXPR-34, CTRL-16).
    judging_nothing: bool,
    /// The parameter locations with finite choices while reading a deferred
    /// arm for D2–D4. An empty list still enables admission (GEN-7b to GEN-7d).
    branch_memberships: Option<Rc<[Location]>>,
    /// Those locations in an arm of a pack guard of which only a loop over the
    /// fields of a generic struct is read for D2–D4 (GEN-7j).
    field_loops: Option<Rc<[Location]>>,
}

/// What of a deferred arm is read for its declaration admission (GEN-7j).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ArmAdmission {
    /// Nothing.
    Nothing,
    /// The body of each loop over the fields of a generic struct, which the
    /// declaration checks for every layout (CTRL-12).
    FieldLoops,
    /// The whole arm.
    Whole,
}

impl ArmAdmission {
    /// The whole arm where `admit`.
    pub(super) fn when(admit: bool) -> Self {
        if admit { Self::Whole } else { Self::Nothing }
    }
}

/// One temporary position of [`Modes`], for [`super::Typer::with_position`]. Only
/// this file can reach the field.
pub(super) struct Position<T>(fn(&mut Modes) -> &mut T);

impl<T> Position<T> {
    /// Exchange this position with its saved value on entry and exit.
    pub(super) fn swap(&self, modes: &mut Modes, saved: &mut T) {
        std::mem::swap((self.0)(modes), saved);
        modes.check_place();
    }
}

/// The positions a reader can take for a time.
impl Modes {
    /// TIME-7: the publication site and the type of its target.
    pub(super) const RELAY: Position<Option<Rc<(Location, Type)>>> =
        Position(|modes| &mut modes.relay);
    /// CTRL-10, EXPR-6: subtrees skipped in the current generic argument.
    pub(super) const SKIPPED: Position<Option<Rc<[Location]>>> =
        Position(|modes| &mut modes.skipped);
    /// Composition, or outside it (FN-3).
    pub(super) const GRAPH: Position<bool> = Position(|modes| &mut modes.graph);
    /// An expression that must be a compile-time constant (UNIT-13).
    pub(super) const COMPILE_TIME: Position<bool> = Position(|modes| &mut modes.compile_time);
    /// Value code, or outside it (GEN-5).
    pub(super) const VALUE_CODE: Position<bool> = Position(|modes| &mut modes.value_code);
    /// Another hook, or none.
    pub(super) const HOOK: Position<Option<Hook>> = Position(|modes| &mut modes.hook);
    /// The condition of a `when` (TIME-3).
    pub(super) const HEADER: Position<bool> = Position(|modes| &mut modes.header);
    /// The initializer of a node's declaration, or none.
    pub(super) const INITIALIZER: Position<Option<Initializer>> =
        Position(|modes| &mut modes.initializer);
    /// The call an `eval` takes (TST-5).
    pub(super) const EVALUATING: Position<bool> = Position(|modes| &mut modes.evaluating);
    /// The cold operand of `type(...)` (TYPE-18).
    pub(super) const TYPE_QUERY: Position<bool> = Position(|modes| &mut modes.type_query);
    /// Whether a cold query may read a temporal payload (TYPE-18).
    pub(super) const QUERY_PAYLOAD: Position<bool> = Position(|modes| &mut modes.query_payload);
    /// A dictionary entry with partial tuple context (EXPR-9).
    pub(super) const INFERRED_TUPLE: Position<Option<Rc<[Location]>>> =
        Position(|modes| &mut modes.inferred_tuple);
    /// Context holes in tuple entries and whether the original place is unknown.
    pub(super) const INFERRED_LIST_HOLES: Position<Option<(Rc<[Location]>, bool)>> =
        Position(|modes| &mut modes.inferred_list_holes);
    /// A child endpoint being named (TIME-9).
    pub(super) const NAMING: Position<Option<Location>> = Position(|modes| &mut modes.naming);
    /// A value given to a `ref` result (FN-16).
    pub(super) const DESIGNATING: Position<Option<Location>> =
        Position(|modes| &mut modes.designating);
    /// The outer projection of a plain assignment (GEN-20e).
    pub(super) const WRITING_MEMBER: Position<Option<Location>> =
        Position(|modes| &mut modes.writing_member);
    /// The outer projection of a compound assignment (GEN-20d).
    pub(super) const CHANGING_MEMBER: Position<Option<Location>> =
        Position(|modes| &mut modes.changing_member);
    /// A call that a lifted value function takes (GEN-5c condition 6).
    pub(super) const LIFTED_CALL: Position<Option<Location>> =
        Position(|modes| &mut modes.lifted_call);
    /// An initializer that holds a child (ERR-14).
    pub(super) const BINDING_CHILD: Position<Option<Location>> =
        Position(|modes| &mut modes.binding_child);
    /// What may hold an anonymous function (FN-7, FN-17).
    pub(super) const HOLDING_FUNCTION: Position<Option<Location>> =
        Position(|modes| &mut modes.holding_function);
    /// What may hold a capture whole (ERR-7).
    pub(super) const HOLDING_CAPTURE: Position<Option<CapturePlace>> =
        Position(|modes| &mut modes.holding_capture);
    /// The callable a `capture` names (ERR-7).
    pub(super) const CALLABLE: Position<Option<Site>> = Position(|modes| &mut modes.callable);
    /// A deeper block whose result is used (SOURCE-4).
    pub(super) const VALUED: Position<u32> = Position(|modes| &mut modes.valued);
    /// A Boolean category probe (EXPR-6).
    pub(super) const PROBING_LOGIC: Position<bool> = Position(|modes| &mut modes.probing_logic);
    /// A trial of a stated membership's member (GEN-3, GEN-7).
    pub(super) const TRYING_MEMBER: Position<bool> = Position(|modes| &mut modes.trying_member);
    /// The categories an instance may give (GEN-7e).
    pub(super) const SUPPOSED: Position<Option<Supposed>> = Position(|modes| &mut modes.supposed);
    /// A callback whose part check waits (OPS-2).
    pub(super) const DEFER_PARTS: Position<bool> = Position(|modes| &mut modes.defer_parts);
    /// A call that only the functions given to the instance settle (GEN-7).
    pub(super) const GIVEN_FUNCTIONS: Position<bool> = Position(|modes| &mut modes.given_functions);
    /// A trial of a branch for what its tests name (EXPR-34, GEN-7j).
    pub(super) const NAMING_TESTS: Position<bool> = Position(|modes| &mut modes.naming_tests);
    /// A trial of an argument for its type alone (EXPR-34, CTRL-16).
    pub(super) const JUDGING_NOTHING: Position<bool> = Position(|modes| &mut modes.judging_nothing);
    /// Declaration admission in a deferred arm (GEN-7j).
    pub(super) const BRANCH_MEMBERSHIPS: Position<Option<Rc<[Location]>>> =
        Position(|modes| &mut modes.branch_memberships);
    /// Declaration admission in the generic field loops of an arm (GEN-7j).
    pub(super) const FIELD_LOOPS: Position<Option<Rc<[Location]>>> =
        Position(|modes| &mut modes.field_loops);
}

/// What a reader asks of its modes.
impl Modes {
    /// TIME-7: no conversion takes place when an input is passed on.
    pub(super) fn relays(&self, at: Location, input: &Type) -> bool {
        self.relay.as_deref().is_some_and(|(site, place)| {
            at == *site
                && (input == place || matches!(place, Type::Nullable(inner) if input == &**inner))
        })
    }

    /// EXPR-9: an instance cannot introduce duplicates in skipped braces.
    pub(super) fn skipped(&self, at: Location) -> bool {
        self.skipped.as_deref().is_some_and(|parts| {
            parts.iter().any(|part| {
                part.file == at.file
                    && part.span.start <= at.span.start
                    && at.span.end <= part.span.end
            })
        })
    }

    /// In composition (FN-3).
    pub(super) fn graph(&self) -> bool {
        self.graph
    }

    /// In an expression that must be a compile-time constant (UNIT-13).
    pub(super) fn compile_time(&self) -> bool {
        self.compile_time
    }

    /// In value code that selects among all candidates (GEN-5).
    pub(super) fn value_code(&self) -> bool {
        self.value_code
    }

    /// In a statement of a source that can yield (SOURCE-1).
    pub(super) fn generating(&self) -> bool {
        self.generating
    }

    /// The current hook.
    pub(super) fn hook(&self) -> Option<Hook> {
        self.hook
    }

    /// In the condition of a `when` (TIME-3).
    pub(super) fn header(&self) -> bool {
        self.header
    }

    /// The current node or source initializer.
    pub(super) fn initializer(&self) -> Option<Initializer> {
        self.initializer
    }

    /// Whether an `eval` waits for its call (TST-5).
    pub(super) fn evaluating(&self) -> bool {
        self.evaluating
    }

    /// In the cold operand of `type(...)` (TYPE-18).
    pub(super) fn type_query(&self) -> bool {
        self.type_query
    }

    /// Whether the enclosing hook supplies the query's local types (FN-12).
    pub(super) fn query_payload(&self) -> bool {
        self.query_payload
    }

    /// Whether the tuple has only its siblings to supply context (EXPR-9).
    pub(super) fn inferred_tuple(&self, at: Location) -> bool {
        self.inferred_tuple
            .as_ref()
            .is_some_and(|tails| tails.contains(&at))
    }

    /// A marked position is read without a place, or with an unknown place
    /// when the enclosing list's place is still unknown.
    pub(super) fn inferred_list_hole(&self, at: Location) -> Option<bool> {
        self.inferred_list_holes
            .as_ref()
            .and_then(|(positions, probing)| positions.contains(&at).then_some(*probing))
    }

    /// The child endpoint being named (TIME-9).
    pub(super) fn naming(&self) -> Option<Location> {
        self.naming
    }

    /// The place given to a `ref` result (FN-16).
    pub(super) fn designating(&self) -> Option<Location> {
        self.designating
    }

    /// The outer projection of a plain assignment (GEN-20e).
    pub(super) fn writing_member(&self) -> Option<Location> {
        self.writing_member
    }

    /// The outer projection of a compound assignment (GEN-20d).
    pub(super) fn changing_member(&self) -> Option<Location> {
        self.changing_member
    }

    /// Whether the call at `at`, its list or the token of its symbol, is read
    /// for a parameter of a value function that lifting calls. The location
    /// tells it from a call inside it.
    pub(super) fn lifts_call(&self, at: Location) -> bool {
        self.lifted_call == Some(at)
    }

    /// The call a lifted value function takes (GEN-5c condition 6).
    pub(super) fn lifted_call(&self) -> Option<Location> {
        self.lifted_call
    }

    /// The initializer that holds a child (ERR-14).
    pub(super) fn binding_child(&self) -> Option<Location> {
        self.binding_child
    }

    /// The place that may hold an anonymous function (FN-7, FN-17).
    pub(super) fn holding_function(&self) -> Option<Location> {
        self.holding_function
    }

    /// The place that may hold a capture whole (ERR-7).
    pub(super) fn holding_capture(&self) -> Option<CapturePlace> {
        self.holding_capture
    }

    /// The callable a `capture` names (ERR-7).
    pub(super) fn callable(&self) -> Option<Site> {
        self.callable
    }

    /// In an `expect` line's condition (FN-20).
    pub(super) fn expecting(&self) -> bool {
        self.expecting
    }

    /// The depth of blocks whose results are used (SOURCE-4).
    pub(super) fn valued(&self) -> u32 {
        self.valued
    }

    /// In a Boolean category probe (EXPR-6).
    pub(super) fn probing_logic(&self) -> bool {
        self.probing_logic
    }

    /// In a trial of a stated membership's member (GEN-3, GEN-7).
    pub(super) fn trying_member(&self) -> bool {
        self.trying_member
    }

    /// What the value at `at` is taken to be in a trial of an instance's
    /// selection (GEN-7e).
    pub(super) fn supposed(&self, at: Location) -> Option<ValueCategory> {
        (self.supposed.as_deref()?.iter())
            .find(|(place, _)| *place == at)
            .map(|(_, category)| *category)
    }

    /// Whether a default's dependencies are read from both arms (UNIT-8).
    pub(super) fn lexical_default_dependencies(&self) -> bool {
        self.lexical_default_dependencies
    }

    /// In a parameter's default (GEN-7).
    pub(super) fn reading_default(&self) -> bool {
        self.default
    }

    /// In the private read of a partly known default (GEN-7).
    pub(super) fn reporting_default_slots(&self) -> bool {
        self.reporting_default_slots
    }

    /// Whether a callback's part check waits (OPS-2).
    pub(super) fn defer_parts(&self) -> bool {
        self.defer_parts
    }

    /// Whether a function parameter is read as the function given (FN-17).
    pub(super) fn given_functions(&self) -> bool {
        self.given_functions
    }

    /// Whether a branch is read for what its tests name (EXPR-34, GEN-7j).
    pub(super) fn naming_tests(&self) -> bool {
        self.naming_tests
    }

    /// Whether what the declaration reads here is judged for its instances:
    /// no trial that leaves its tests and branches to them (EXPR-34, CTRL-16).
    pub(super) fn judges_for_instances(&self) -> bool {
        !self.naming_tests && !self.judging_nothing
    }

    /// Whether the current arm read keeps declaration admission reports.
    pub(super) fn admitting_branch(&self) -> bool {
        self.branch_memberships.is_some()
    }

    /// Locations whose finite choices can affect fitting in this admission read.
    pub(super) fn branch_memberships(&self) -> Option<&Rc<[Location]>> {
        self.branch_memberships.as_ref()
    }

    /// The same where only the arm's generic field loops are admitted.
    pub(super) fn field_loops(&self) -> Option<&Rc<[Location]>> {
        self.field_loops.as_ref()
    }
}

/// The flags of [`Modes`] that say where the code stands, as [`Place::of`]
/// takes them.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Flags {
    /// The code composes (FN-3), in whichever place the others say.
    pub(super) graph: bool,
    /// Value code that selects among all candidates: a test, a `bind`, a run
    /// statement, or with `hook` an application's store (GEN-5, TST-3, UNIT-14).
    pub(super) value_code: bool,
    /// The hook in force: a node's or a source's, or the `start` that an
    /// application's store is read as (TIME-3, UNIT-14).
    pub(super) hook: Option<Hook>,
    /// The condition of a `when` (TIME-3).
    pub(super) header: bool,
    /// The initializer of a node's `state` or `cache`, or of a source's
    /// `state`; `None` in that of a source's `cache` (TIME-1, TIME-5).
    pub(super) initializer: Option<Initializer>,
    /// A statement of a source that can yield (SOURCE-1).
    pub(super) generating: bool,
    /// The condition of an `expect` line (FN-20).
    pub(super) expecting: bool,
}

/// Where the code stands, by the flags that say it.
impl Modes {
    /// The place the flags mean; `None` for a combination [`Place::of`]
    /// does not list.
    fn place(&self) -> Option<Place> {
        Place::of(Flags {
            graph: self.graph,
            value_code: self.value_code,
            hook: self.hook,
            header: self.header,
            initializer: self.initializer,
            generating: self.generating,
            expecting: self.expecting,
        })
    }

    /// Refuses, in a debug build, flags that mean no place. Each setter of
    /// one of them ends with it. A position is also put back while a panic
    /// unwinds, where a second panic would abort: nothing is refused then.
    fn check_place(&self) {
        debug_assert!(
            self.place().is_some() || std::thread::panicking(),
            "no place has these flags: {self:?}"
        );
    }
}

/// What a read sets and leaves, one method for each kind of read, and what
/// it takes.
impl Modes {
    /// Takes the pending eval position so only the target call sees it (TST-5).
    pub(super) fn take_eval(&mut self) -> bool {
        std::mem::take(&mut self.evaluating)
    }

    /// Reads what follows as value code, outside a graph: what a `bind`
    /// writes (SVC-11 item 4).
    pub(super) fn enter_value_code(&mut self) {
        self.graph = false;
        self.value_code = true;
        self.check_place();
    }

    /// Reads what follows as composition: a graph's body (FN-3).
    pub(super) fn enter_graph(&mut self) {
        self.graph = true;
        self.check_place();
    }

    /// Reads the conditions of a declaration's `expect` lines (FN-20), a
    /// graph's where `graph`.
    pub(super) fn enter_condition(&mut self, graph: bool) {
        self.graph = graph;
        self.expecting = true;
        self.check_place();
    }

    /// Reads the defaults of a declaration's parameters (GEN-7).
    pub(super) fn enter_defaults(&mut self) {
        self.default = true;
    }

    /// Reads a default for its dependencies, both arms of it (UNIT-8).
    pub(super) fn enter_lexical_defaults(&mut self) {
        self.lexical_default_dependencies = true;
    }

    /// Reads a partly known generic default for its selections (GEN-7).
    pub(super) fn enter_default_slots(&mut self) {
        self.reporting_default_slots = true;
    }

    /// Selects candidates as `composition` does, the temporal ones too, or
    /// as other code does (GEN-5).
    pub(super) fn select_in_composition(&mut self, composition: bool) {
        self.graph = composition;
        self.check_place();
    }

    /// Reads a format pattern in the phase its call was read in (FMT-9, TST-3).
    pub(super) fn enter_pattern(&mut self, graph: bool, value_code: bool) {
        self.graph = graph;
        self.value_code = value_code;
        self.check_place();
    }

    /// Begins a statement of a source that can yield (SOURCE-1).
    pub(super) fn enter_pass(&mut self) {
        self.generating = true;
        self.check_place();
    }

    /// Ends what [`Modes::enter_pass`] began.
    pub(super) fn leave_pass(&mut self) {
        self.generating = false;
        self.check_place();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn setters_follow_the_place() {
        let mut modes = Modes::default();
        modes.enter_value_code();
        assert_eq!(modes.place(), Some(Place::Code { graph: false }));
        let mut saved = Some(Hook::Start);
        Modes::HOOK.swap(&mut modes, &mut saved);
        assert_eq!(modes.place(), Some(Place::Store { graph: false }));
        Modes::HOOK.swap(&mut modes, &mut saved);
        assert_eq!(modes.place(), Some(Place::Code { graph: false }));
    }

    #[test]
    #[cfg(debug_assertions)]
    #[should_panic(expected = "no place has these flags")]
    fn a_setter_refuses_flags_that_mean_no_place() {
        let mut modes = Modes::default();
        modes.enter_pass();
        Modes::HOOK.swap(&mut modes, &mut Some(Hook::Start));
    }
}
