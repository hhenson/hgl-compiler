//! What a node has of its run: the capabilities that it injects, and which of its inputs
//! are active (TIME-8, TIME-9, CAP-1 to CAP-6). Part of the writer of value code.
//!
//! ```text
//! scheduler, alarm   a field of the piece, which the engine is given by `timer`
//! clock, logger      asked of the run's `Cx` where they are used
//! global_state       the same, and of the wiring in a graph (FN-9)
//! activate(x)        a field of the piece, which the engine is given by `activity`
//! ```
//!
//! A value function takes one as an argument of its own. Lowering says what woke the node
//! ([`Waking`], `Guard::Woken`) and which marks it needs (`Node::uses`), so that a node
//! which asks nothing has none of this.

use std::fmt::Write as _;

use hgl_analyser::hir::{EndpointOperation, Value as Literal};
use hgl_analyser::instance_set::TypeKey;
use hgl_analyser::{Argument, Detail, Injectable, Program, Type};
use hgl_diagnostics::Location;
use hgl_lower::capabilities::property;
use hgl_lower::code::{Call, Constant, Member, Step, Taken, Target, Value, ValueKind, Waking};
use hgl_lower::instances::Instance;
use hgl_lower::nodes::{Node, Role, Timer};
use hgl_lower::store::Keys;

use super::cells::Cells;
use super::repr::Repr;
use super::values::evaluation;
use super::{Cycle, Writer};
use crate::composites::{OUTCOME, PATH};
use crate::graphs::{MEMBER, enum_member, scalar_type};
use crate::program::place;

/// The run, as the body of a hook asks it. `names` keeps this name and the next three from
/// those of a program.
const CONTEXT: &str = "_run";
/// Whether an active input woke the evaluation, as it was entered (TIME-3).
pub(super) const INPUT_WOKE: &str = "_input_woke";
/// Whether the node's timer did (TIME-9, TIME-11).
pub(super) const TIMER_WOKE: &str = "_timer_woke";
/// The field that has the activity of the inputs.
const ACTIVITY: &str = "_activity";

/// The Rust of a `datetime`.
const DATETIME: &str = "::hgl_value_rules::temporal::DateTime";

/// Which hook is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Within {
    /// A handler, or code that is in no node.
    Handler,
    /// `start`, which has no input.
    Start,
    /// `stop`, in which every input is passive (TIME-5).
    Stop,
}

/// A capability that is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Capability {
    Logger,
    Clock,
    Store,
    Scheduler,
    Alarm,
    /// The configuration of an integration test (RUN-6).
    Config,
}

impl Capability {
    /// The one that `ty` is the type of (CAP-1).
    pub(super) fn of(program: &Program, ty: &Type) -> Option<Self> {
        let Type::Named { name, .. } = ty else {
            return None;
        };
        if !program.is_capability_type(ty) {
            return None;
        }
        Some(match name.as_str() {
            "Logger" => Self::Logger,
            "Clock" => Self::Clock,
            "GlobalState" => Self::Store,
            "Scheduler" => Self::Scheduler,
            "Alarm" => Self::Alarm,
            "RunConfig" => Self::Config,
            _ => return None,
        })
    }

    /// The Rust type of a parameter that takes it. A timer comes with the run, whose
    /// times and log a request needs.
    pub(super) fn parameter(self) -> &'static str {
        match self {
            Self::Logger => "::hgl_engine::Logger<'_>",
            Self::Clock => "::hgl_engine::Clock<'_>",
            Self::Store => "&::hgl_engine::Store",
            Self::Scheduler => "(&mut ::hgl_engine::Scheduler, &::hgl_engine::Cx<'_>)",
            Self::Alarm => "(&mut ::hgl_engine::Alarm, &::hgl_engine::Cx<'_>)",
            Self::Config => "::hgl_engine::RunConfig",
        }
    }

    pub(super) fn is_timer(self) -> bool {
        matches!(self, Self::Scheduler | Self::Alarm)
    }
}

/// The engine's name of a timer, of its type and of its variant in `Timer`.
fn timer_type(timer: Timer) -> &'static str {
    match timer {
        Timer::Scheduler => "Scheduler",
        Timer::Alarm => "Alarm",
    }
}

/// END-5. Whether a hook of the node switches one of its inputs.
fn switches(node: &Node) -> bool {
    let mut inputs = node.inputs.iter();
    inputs.any(|input| input.switched || input.paused)
}

/// What an operation on a capability is given.
#[derive(Default)]
struct Given<'v> {
    /// The statements that hold its arguments, in the order of evaluation (EXPR-2).
    before: String,
    /// The capability.
    subject: Option<&'v Value>,
    /// The Rust of each other argument, by the name of its parameter.
    named: Vec<(String, String)>,
    /// Whether the key is a literal, which the analyser has checked (TIME-12).
    literal_key: bool,
}

impl Given<'_> {
    fn named(&self, name: &str) -> &str {
        let mut named = self.named.iter();
        named
            .find(|(parameter, _)| parameter == name)
            .map_or("", |(_, text)| text)
    }
}

impl Writer<'_> {
    /// SOURCE-1. The capabilities of a source, none of which is written yet.
    pub(super) fn refuse_injected(&mut self, node: &Node) {
        for supplied in &node.injected {
            let what = format!("the capability `{}`", self.bindings[supplied.local].name);
            self.decline(supplied.at, what);
        }
    }

    /// What of the node's capabilities is not written, each where it stands.
    pub(super) fn refuse_capabilities(&mut self, node: &Node, instance: Option<&Instance>) {
        let program = self.lowered.program;
        for supplied in &node.injected {
            let binding = &self.bindings[supplied.local];
            let kind = Capability::of(program, &binding.ty);
            if matches!(kind, None | Some(Capability::Config)) {
                let what = format!("the capability `{}`", binding.name);
                self.decline(supplied.at, what);
            }
            // TIME-7. The output has a timer of its own there.
            if self.inline_time && supplied.kind.is_timer() {
                let what = format!("`{}` beside a window of a duration", binding.name);
                self.decline(supplied.at, what);
            }
            // CAP-6, FN-1. Such a key is checked as the graph is built.
            if supplied.kind == Injectable::GlobalState {
                let (module, declaration) = node.of.declaration;
                let unit = &program.modules[module];
                let Detail::Callable(signature) = &unit.details[declaration] else {
                    unreachable!("a declared node has a callable signature");
                };
                let (signature, body) = match instance {
                    Some(instance) => (&instance.signature, Some(&instance.body)),
                    None => (signature, unit.bodies[declaration].as_ref()),
                };
                let instances = &self.lowered.instances;
                let keys = body
                    .map(|body| Keys::of(program, instances, module, declaration, signature, body));
                if keys.is_some_and(|keys| keys.recorder || !keys.values.is_empty()) {
                    self.decline(supplied.at, "a store key that the node's settings give");
                }
            }
        }
        // TIME-5. `stop` has the output as an input has its own.
        if let (Some(stop), Some(output)) = (&node.stop, &node.output)
            && node.locals.iter().any(|local| local.role == Role::Out)
            && scalar_type(&output.ty).is_none()
        {
            let what = format!("a `stop` hook beside an injected `{}`", output.ty);
            self.decline(stop.source.at, what);
        }
    }

    /// The fields of the piece for its timer and its activity.
    pub(super) fn run_fields(&self, node: &Node, cells: &mut Cells) {
        let mut field = |name: &str, ty: &str| {
            let _ = write!(cells.fields, " {name}: ::hgl_engine::{ty},");
            let _ = write!(cells.names, " {name}: ::hgl_engine::{ty}::new(),");
        };
        if let Some((timer, local)) = node.timer {
            field(&self.locals[local], timer_type(timer));
        }
        if switches(node) {
            field(ACTIVITY, "Activity");
        }
    }

    /// The marks of the piece and the methods that give the engine these fields, each only
    /// where the node uses it (CAP-4, CAP-8, END-5).
    pub(super) fn run_marks(&self, node: &Node) -> String {
        let mut text = String::new();
        if node.uses.dated {
            text.push_str("        const DROPS: bool = true;\n");
        }
        if node.uses.clocked {
            text.push_str("        const CLOCKED: bool = true;\n");
        }
        if switches(node) {
            let inputs = node.inputs.iter().enumerate();
            let switched = inputs
                .filter(|(_, input)| input.switched || input.paused)
                .fold(0u64, |mask, (slot, _)| mask | (1 << slot));
            let _ = writeln!(
                text,
                "        const SWITCHED: u64 = {switched:#b};\n        \
                 fn activity(&mut self) -> Option<&mut ::hgl_engine::Activity> {{ Some(&mut self.{ACTIVITY}) }}"
            );
        }
        if let Some((timer, local)) = node.timer {
            let (name, timer) = (&self.locals[local], timer_type(timer));
            let _ = writeln!(
                text,
                "        fn timer(&mut self) -> Option<::hgl_engine::Timer<'_>> {{ Some(::hgl_engine::Timer::{timer}(&mut self.{name})) }}"
            );
        }
        text
    }

    /// Whether an active input woke the evaluation, by a tick or a loss (TIME-3). An input
    /// that is switched is asked for as the last evaluation left it.
    pub(super) fn input_woke(&self, node: &Node) -> String {
        if switches(node) {
            return format!("self.{ACTIVITY}.input_woke()");
        }
        let active = node.inputs.iter().filter(|input| input.active);
        let changed: Vec<_> = active
            .map(|input| format!("{PATH}::Seen::changed(&{})", self.view(input.local)))
            .collect();
        if changed.is_empty() {
            "false".to_owned()
        } else {
            changed.join(" || ")
        }
    }

    /// What a hook has before its statements: the run, and what woke the node. That is read
    /// once: a handler can ask for another wake or switch an input (TIME-9).
    pub(super) fn run_entry(&self, node: &Node, edits: bool) -> String {
        if node.injected.is_empty() {
            return String::new();
        }
        let run = if edits { "&temp2.aside()" } else { "&*temp2" };
        let mut text = format!("            let {CONTEXT} = {run};\n");
        let Some((timer, local)) = node.timer.filter(|_| self.within == Within::Handler) else {
            return text;
        };
        let input_woke = self.input_woke(node);
        let name = &self.locals[local];
        let due = match timer {
            Timer::Scheduler => format!("self.{name}.is_scheduled_now()"),
            Timer::Alarm => format!("self.{name}.is_due()"),
        };
        let timer_woke = if timer.yields_to_input() {
            format!("{due} && !{INPUT_WOKE}")
        } else {
            due
        };
        let _ = writeln!(
            text,
            "            let {INPUT_WOKE}: bool = {input_woke};\n            \
             let {TIMER_WOKE}: bool = {timer_woke};"
        );
        text
    }

    /// The `start` and the `stop` of the piece, where the node has them (TIME-5), and a
    /// `start` for the checks that read no input. `given`
    /// binds its settings, and `inputs` is the pattern of its views.
    pub(super) fn lifecycle(&mut self, node: &Node, given: &str, inputs: &str) -> String {
        let mut text = String::new();
        // FMT-9. Neither hook binds the time of the cycle for a text.
        self.cycle = Cycle::None;
        if node.start.is_some() || self.checks_start() {
            self.within = Within::Start;
            // FN-20. The checks come before the hook's own statements.
            let checks = self.start_checks(3);
            let hook = node.start.as_ref();
            let body = hook.map_or_else(String::new, |start| self.block(&start.code, 3));
            let entry = self.run_entry(node, false);
            let _ = write!(
                text,
                "        const STARTS: bool = true;
        fn start(&mut self, temp1: &Self::Consts, temp2: &mut Cx<'_>) -> Result<(), Fault> {{
{entry}{given}{checks}{body}            Ok(())
        }}
"
            );
        }
        if let Some(stop) = &node.stop {
            self.within = Within::Stop;
            let body = self.block(&stop.code, 3);
            let entry = self.run_entry(node, false);
            let _ = write!(
                text,
                "        const STOPS: bool = true;
        fn stop(
            &mut self,
            temp1: &Self::Consts,
            {inputs}: <Self::In as ::hgl_engine::Inputs>::Views<'_>,
            temp0: ::hgl_engine::In<'_, Self::Out>,
            temp2: &mut Cx<'_>,
        ) -> Result<(), Fault> {{
{entry}{given}{body}            Ok(())
        }}
"
            );
        }
        self.within = Within::Handler;
        text
    }

    /// The test that a handler needs for the cause of the evaluation (TIME-3).
    pub(super) fn woken(&self, wake: hgl_lower::nodes::Wake) -> String {
        match wake {
            hgl_lower::nodes::Wake::Input => INPUT_WOKE.to_owned(),
            hgl_lower::nodes::Wake::Timer => TIMER_WOKE.to_owned(),
        }
    }

    /// The Rust of `value` where it asks the run or changes what wakes the node. `None` for
    /// any other value.
    pub(super) fn of_run(&mut self, value: &Value, depth: usize) -> Option<String> {
        use ValueKind as K;
        match &value.kind {
            K::Typed(_) if let Some(waking) = &value.waking => Some(self.waking(waking, value.at)),
            K::Typed(_)
                if let Some(of) = &value.member
                    && let Some(kind) = Capability::of(self.lowered.program, &of.of.ty) =>
            {
                Some(self.run_property(kind, of, &value.ty, value.at))
            }
            K::Ask(EndpointOperation::IsActive, Some(inputs))
                if let [local] = inputs.as_slice()
                    && let Some(node) = self.node =>
            {
                if self.starting {
                    return Some(
                        self.missing(value.at, "`is_active` in the first value of a cell"),
                    );
                }
                let slot = node.inputs.iter().position(|input| input.local == *local)?;
                if switches(node) {
                    Some(format!("self.{ACTIVITY}.is_active({slot})"))
                } else {
                    (self.within == Within::Stop).then(|| "false".to_owned())
                }
            }
            // ERR-5, ERR-15. The place takes the value, or null. A failure is that of the
            // function's own result, where it gives one.
            K::Take(Taken::Result, of) if let Some(call) = store_read(of) => {
                let get = self.store_get(call, depth);
                Some(if self.propagates.result {
                    format!(
                        "(match {get} {{ Ok(temp3) => temp3, \
                         Err(temp3) => return Ok({OUTCOME}::Err(temp3.into())) }})"
                    )
                } else {
                    format!("{get}?")
                })
            }
            K::OrNull(of) if let Some(call) = store_read(of) => {
                let flat = match call.generics.as_slice() {
                    [Argument::Type(Type::Nullable(_))] => ".flatten()",
                    _ => "",
                };
                Some(format!("{}.ok(){flat}", self.store_get(call, depth)))
            }
            // ERR-2. The result itself. Without a form of its type no place holds it, and
            // it is only tested or left.
            K::Call(_) if let Some(call) = store_read(value) => {
                let get = self.store_get(call, depth);
                Some(match self.repr(&value.ty) {
                    Some(Repr::Checked(_)) => format!("{OUTCOME}::from{get}"),
                    _ => get,
                })
            }
            K::Call(call) => self.run_operation(call, depth),
            _ => None,
        }
    }

    /// TIME-9, END-5.
    fn waking(&mut self, waking: &Waking, at: Location) -> String {
        let Some(node) = self.node else {
            return self.missing(at, "an endpoint question outside a node");
        };
        // TIME-5. It is evaluated before the node has an evaluation.
        if self.starting {
            let asks = match waking {
                Waking::Scheduled => "`scheduled()` in the first value of a cell",
                Waking::Switch(..) => "a switched input in the first value of a cell",
            };
            return self.missing(at, asks);
        }
        match waking {
            Waking::Scheduled if node.timer.is_some() && self.within == Within::Handler => {
                TIMER_WOKE.to_owned()
            }
            Waking::Scheduled => self.missing(at, "`scheduled()` without a timer"),
            Waking::Switch(on, inputs) => {
                let method = if *on { "activate" } else { "passivate" };
                let mut text = String::from("{ ");
                for local in inputs {
                    let mut all = node.inputs.iter();
                    let Some(slot) = all.position(|input| input.local == *local) else {
                        return self.missing(at, format_args!("`{method}` of no input"));
                    };
                    let _ = write!(text, "self.{ACTIVITY}.{method}({slot}); ");
                }
                text.push('}');
                text
            }
        }
    }

    /// The name of the capability that `value` is, where it can be used.
    fn capability_name(&mut self, value: &Value) -> Option<String> {
        if self.starting {
            self.decline(value.at, "a capability in the first value of a cell");
            return None;
        }
        let local = value
            .local()
            .filter(|&local| self.node.is_none() || self.bindings[local].role == Role::Injected);
        if local.is_none() {
            self.decline(value.at, "a capability under another name");
        }
        Some(self.locals[local?].clone())
    }

    /// What a timer is called on, and the run that a request needs.
    fn timer(&mut self, value: &Value) -> Option<(String, String)> {
        let name = self.capability_name(value)?;
        Some(if self.node.is_some() {
            (format!("self.{name}"), CONTEXT.to_owned())
        } else {
            (format!("{name}.0"), format!("{name}.1"))
        })
    }

    /// The capability `value` of the kind `kind`, to be used or given to a function.
    pub(super) fn lent(&mut self, kind: Capability, value: &Value) -> String {
        if kind.is_timer() {
            // A parameter holds a borrow already, which is lent on.
            let again = if self.node.is_some() { "" } else { "*" };
            return match self.timer(value) {
                Some((timer, run)) => format!("(&mut {again}{timer}, {run})"),
                None => String::new(),
            };
        }
        let Some(name) = self.capability_name(value) else {
            return String::new();
        };
        match kind {
            Capability::Store if self.wiring => "wiring.global_state()".to_owned(),
            _ if self.node.is_none() => name,
            Capability::Logger => format!("{CONTEXT}.logger()"),
            Capability::Clock => format!("{CONTEXT}.clock()"),
            _ => format!("{CONTEXT}.global_state()"),
        }
    }

    /// CAP-8. A property of a capability, which is of the type `ty`.
    fn run_property(&mut self, kind: Capability, of: &Member, ty: &Type, at: Location) -> String {
        let program = self.lowered.program;
        let Step::Member(index) = of.step else {
            return self.missing(at, "a property that is not named");
        };
        let name = property(program, &of.of.ty, index).unwrap_or_default();
        if kind.is_timer() {
            let Some((timer, _)) = self.timer(&of.of) else {
                return String::new();
            };
            return match name {
                "next_scheduled_time" => format!(
                    "{timer}.next_scheduled_time().map(|time| {DATETIME}::from_micros(time).unwrap())"
                ),
                "is_scheduled" | "is_scheduled_now" => format!("{timer}.{name}()"),
                _ => self.missing(at, format_args!("the property `{name}`")),
            };
        }
        let from = self.lent(kind, &of.of);
        match (kind, name) {
            (Capability::Logger, "level") => self.level(&from, ty, at),
            (Capability::Clock, "evaluation_time" | "next_cycle_evaluation_time") => {
                format!("{DATETIME}::from_micros({from}.{name}()).unwrap()")
            }
            (Capability::Clock, "now") => {
                let site = place(self.lowered, self.module, at);
                format!("{DATETIME}::from_micros({from}.now({site})?).unwrap()")
            }
            // CAP-7. As it was supplied, and not the bounds that come of it.
            (Capability::Config, "start" | "end") => {
                format!("{from}.{name}.map(|time| {DATETIME}::from_micros(time).unwrap())")
            }
            (Capability::Config, "length") => {
                format!("{from}.length.map(::hgl_value_rules::temporal::Duration::from_micros)")
            }
            (Capability::Clock, "cycle_time") => {
                format!("::hgl_value_rules::temporal::Duration::from_micros({from}.cycle_time())")
            }
            _ => self.missing(at, format_args!("the property `{name}`")),
        }
    }

    /// CAP-8. The level of the log `from`, as the member of core's enum `ty` in its place.
    fn level(&mut self, from: &str, ty: &Type, at: Location) -> String {
        let program = self.lowered.program;
        if let Type::Named {
            module,
            declaration,
            ..
        } = ty
            && let Detail::Enum(read) = &program.modules[*module].details[*declaration]
        {
            let of = (*module, *declaration);
            let members: Vec<_> = (0..read.members.len())
                .map(|index| enum_member(program, of, index))
                .collect();
            return format!("[{}][{from}.level() as usize]", members.join(", "));
        }
        self.missing(at, "the property `level`")
    }

    /// A call of one of core's operations on a capability, or of `convert` for the number
    /// of a member, such as that of a level (OPS-4). `None` for any other call.
    fn run_operation(&mut self, call: &Call, depth: usize) -> Option<String> {
        let Ok(Target::Operation(id)) = call.target else {
            return None;
        };
        if call.stop.is_some() {
            return None;
        }
        let row = id.get();
        let site = place(self.lowered, self.module, call.site);
        let first = *row.parameters.first()?;
        Some(match (row.name, first) {
            ("convert", "E") if row.result == Some("i64") => {
                return self.member_number(call, depth);
            }
            ("log", "Logger") => {
                let given = self.given(call, depth);
                let logger = self.lent(Capability::Logger, given.subject?);
                let (level, text) = (given.named("level"), given.named("message"));
                format!(
                    "{{ {}{logger}.message(::hgl_engine::Level::of(({level}).index() as usize), {text}); }}",
                    given.before
                )
            }
            ("schedule" | "un_schedule" | "reset", "Scheduler" | "Alarm") => {
                let given = self.given(call, depth);
                let (timer, run) = self.timer(given.subject?)?;
                let (tag, wall) = (given.named("tag"), given.named("on_wall_clock"));
                let at = given.named("at");
                // TIME-8. A `datetime` that has passed is dropped. A duration can fail.
                let asks = match (row.parameters.get(1), first) {
                    _ if row.name == "reset" => "reset()".to_owned(),
                    _ if row.name == "un_schedule" => format!("un_schedule({tag})"),
                    (Some(&"datetime"), "Alarm") => format!("at({at}.micros(), {run})"),
                    (_, "Alarm") => format!("after({at}.micros(), {run}, {site})?"),
                    (Some(&"datetime"), _) => {
                        format!("at({at}.micros(), {tag}, {wall}, {run}, {site})?")
                    }
                    _ => format!("after({at}.micros(), {tag}, {wall}, {run}, {site})?"),
                };
                format!("{{ {}{timer}.{asks}; }}", given.before)
            }
            ("has", "GlobalState") => {
                let given = self.given(call, depth);
                let store = self.lent(Capability::Store, given.subject?);
                let key = given.named("key");
                format!("{{ {}{store}.has({key}, {site})? }}", given.before)
            }
            ("put" | "_store_put", "GlobalState") => {
                let (ty, name) = self.stored_type(call)?;
                let given = self.given(call, depth);
                let store = self.lent(Capability::Store, given.subject?);
                let (key, value) = (given.named("key"), given.named("value"));
                let put = match name {
                    Some(name) => format!("put_of::<{ty}>({key}, {name:?}, {value}, {site})?"),
                    None => format!("put::<{ty}>({key}, {value}, {site})?"),
                };
                format!("{{ {}{store}.{put}; }}", given.before)
            }
            _ => return None,
        })
    }

    /// CAP-6. `get` of the store, as a Rust `Result` whose failure is that of this read.
    fn store_get(&mut self, call: &Call, depth: usize) -> String {
        let site = place(self.lowered, self.module, call.site);
        let Some((ty, name)) = self.stored_type(call) else {
            return String::new();
        };
        let given = self.given(call, depth);
        let Some(subject) = given.subject else {
            return self.missing(call.site, "a `get` of no store");
        };
        let store = self.lent(Capability::Store, subject);
        let key = given.named("key");
        // TIME-12. The run's own key is no failure that a place takes as a value.
        let admits = if given.literal_key {
            String::new()
        } else {
            format!("{store}.admits({key}, {site})?; ")
        };
        let get = match name {
            Some(name) => format!("get_of::<{ty}>({key}, {name:?}, {site})"),
            None => format!("get::<{ty}>({key}, {site})"),
        };
        // A block that starts a statement takes no `?` and no method after it.
        format!("({{ {}{admits}{store}.{get} }})", given.before)
    }

    /// The Rust type of what a `get` or a `put` takes, and its name in HGL where the Rust
    /// type is that of others too, as `set<i64>` and `list<i64>` are both a `Vec<i64>`.
    fn stored_type(&mut self, call: &Call) -> Option<(String, Option<String>)> {
        let program = self.lowered.program;
        let [Argument::Type(ty)] = call.generics.as_slice() else {
            self.decline(call.site, "a stored value of no known type");
            return None;
        };
        let inner = match ty {
            Type::Nullable(inner) => inner,
            ty => ty,
        };
        let key = TypeKey::of(program, ty);
        let (Some(repr), Some(name)) = (self.repr(ty), key.whole()) else {
            self.decline(call.site, format_args!("a stored value of the type `{ty}`"));
            return None;
        };
        let name = scalar_type(inner).is_none().then(|| name.to_owned());
        Some((repr.text(), name))
    }

    /// The arguments of an operation on a capability (EXPR-2). A literal stands in the
    /// call, so that a key or a tag which is written out allocates nothing.
    fn given<'v>(&mut self, call: &'v Call, depth: usize) -> Given<'v> {
        let program = self.lowered.program;
        let mut given = Given::default();
        let (module, declaration) = call.declaration.expect("an operation is declared");
        let Detail::Callable(signature) = &program.modules[module].details[declaration] else {
            unreachable!("an operation has a signature");
        };
        for (index, argument) in evaluation(call) {
            if Capability::of(program, &argument.value.ty).is_some() {
                given.subject = Some(&argument.value);
                continue;
            }
            let Some(parameter) = signature.parameters.get(argument.parameter) else {
                self.decline(call.site, "an argument of no parameter");
                continue;
            };
            let name = &parameter.name;
            let nullable = name == "tag";
            let text = match &argument.value.kind {
                ValueKind::Literal(Constant::Written(Literal::Str(text))) if name != "value" => {
                    given.literal_key |= name == "key";
                    Some(if nullable {
                        format!("Some({text:?})")
                    } else {
                        format!("{text:?}")
                    })
                }
                ValueKind::Literal(Constant::PlacedNull | Constant::Written(Literal::Null))
                    if nullable =>
                {
                    Some("None".to_owned())
                }
                ValueKind::Literal(Constant::Written(Literal::Bool(flag))) if name != "value" => {
                    Some(flag.to_string())
                }
                _ => None,
            };
            let text = text.unwrap_or_else(|| {
                let ty = argument.fits.as_ref().unwrap_or(&argument.held);
                let Some(repr) = self.repr(ty) else {
                    let what = format!("the argument type `{ty}` of `{name}`");
                    return self.missing(argument.value.at, what);
                };
                let operand = self.argument(argument, &repr, depth);
                let held = format!("temp{}", index + 3);
                let _ = write!(given.before, "let {held}: {} = {operand}; ", repr.text());
                match name.as_str() {
                    "tag" => format!("{held}.as_deref()"),
                    "key" | "message" => format!("&{held}"),
                    _ => held,
                }
            });
            given.named.push((name.clone(), text));
        }
        given
    }

    /// OPS-4, TYPE-7. The number of a member of an enum, whose place a `Member` has.
    fn member_number(&mut self, call: &Call, depth: usize) -> Option<String> {
        let [argument] = call.arguments.as_slice() else {
            return None;
        };
        let ty = &argument.value.ty;
        let Type::Named {
            module,
            declaration,
            ..
        } = ty
        else {
            return None;
        };
        let read = &self.lowered.program.modules[*module].details[*declaration];
        let (Detail::Enum(read), Some(Repr::Scalar(MEMBER))) = (read, self.repr(ty)) else {
            return None;
        };
        let numbers: Option<Vec<i64>> = read.members.iter().map(|member| member.value).collect();
        let numbers = numbers?;
        let member = self.value(&argument.value, depth);
        Some(
            if (0..).zip(&numbers).all(|(place, number)| place == *number) {
                format!("i64::from(({member}).index())")
            } else {
                format!(
                    "({numbers:?} as [i64; {}])[({member}).index() as usize]",
                    numbers.len()
                )
            },
        )
    }
}

/// The call, where `value` is a `get` of the store.
fn store_read(value: &Value) -> Option<&Call> {
    let ValueKind::Call(call) = &value.kind else {
        return None;
    };
    let Ok(Target::Operation(id)) = call.target else {
        return None;
    };
    let row = id.get();
    let reads = row.name == "get" && row.parameters.first() == Some(&"GlobalState");
    (reads && call.stop.is_none()).then_some(call)
}
