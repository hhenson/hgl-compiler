//! The Rust names of a program: of its crates, functions, tests and locals.
//! Part of the hgl-rust transpiler.
//!
//! An HGL name (LEX-1) is a Rust one too, unless Rust or the generated code
//! has a use for it: then it gets a `_` at its end ([`Names::give`]). Every
//! name that stands in a generated file and comes from HGL goes through here.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use hgl_analyser::{DeclarationKind, Phase, Program, Role};
use hgl_lower::Lowered;
use hgl_lower::instances::Instance;
use hgl_lower::pieces::Used;

use crate::designations::Designations;
use crate::{PROGRAM, runtime};

/// Rust's reserved words, those kept for later among them (edition 2024). HGL
/// reserves some too, and those never get here.
const KEYWORDS: &[&str] = &[
    "Self", "abstract", "as", "async", "await", "become", "box", "break", "const", "continue",
    "crate", "do", "dyn", "else", "enum", "extern", "false", "final", "fn", "for", "gen", "if",
    "impl", "in", "let", "loop", "macro", "match", "mod", "move", "mut", "override", "priv", "pub",
    "ref", "return", "self", "static", "struct", "super", "trait", "true", "try", "type", "typeof",
    "unsafe", "unsized", "use", "virtual", "where", "while", "yield",
];

/// What generated code names without a path: the constructors of Rust's
/// prelude, which a `let` cannot bind, what it takes from the engine and the
/// test host, and its own. Those that only nodes use (slice R2.4) are here
/// already, so that a program's names stay as they are.
const WRITTEN: &[&str] = &[
    "Cx",
    "Err",
    "FILE",
    "Failures",
    "Fault",
    "HELD",
    "In",
    "NodeDesc",
    "None",
    "Ok",
    "Out",
    "Piece",
    "Place",
    "Running",
    "Some",
    "TestResult",
    "Wire",
    "Wiring",
    "_activity",
    "_called",
    "_cleared",
    "_follows",
    "_graph",
    "_input_woke",
    "_left",
    "_right",
    "_run",
    "_seen",
    "_started",
    "_timer_woke",
    "_within",
    "at",
    "cases",
    "cycle_now",
    "failed",
    "given_results",
    "settings_value",
    "settings_key",
    "stored",
    "test",
    "tests",
    "wiring",
];

/// The crates that every Rust program can name, and the one that `rustc`
/// builds tests with.
const RUST_CRATES: &[&str] = &["alloc", "core", "proc_macro", "std", "test"];

/// LEX-1, UNIT-1: valid module names that Windows reserves as devices
/// and Cargo warns about as packages, even on other platforms.
const WINDOWS_DEVICES: &[&str] = &[
    "con", "prn", "aux", "nul", "com1", "com2", "com3", "com4", "com5", "com6", "com7", "com8",
    "com9", "lpt1", "lpt2", "lpt3", "lpt4", "lpt5", "lpt6", "lpt7", "lpt8", "lpt9",
];

/// The names given in one Rust scope.
#[derive(Debug, Default)]
pub(crate) struct Names {
    taken: HashSet<String>,
}

impl Names {
    /// A Rust name for the HGL name `name`, which no other call gave: the name
    /// itself, or with a `_` more for each one that is taken.
    pub(crate) fn give(&mut self, name: &str) -> String {
        let mut name = name.to_string();
        while kept(&name) || !self.taken.insert(name.clone()) {
            name.push('_');
        }
        name
    }
}

/// Whether Rust or the generated code has a use for `name`.
fn kept(name: &str) -> bool {
    let numbered = [
        TEMPORARY,
        INPUT,
        CELL,
        MEMBER,
        ANONYMOUS,
        "default_arg_",
        "positions_",
        PASSES,
        FOLLOWED,
        AHEAD,
    ]
    .iter()
    .any(|prefix| {
        name.strip_prefix(*prefix).is_some_and(|suffix| {
            !suffix.is_empty() && suffix.bytes().all(|byte| byte.is_ascii_digit())
        })
    });
    numbered || KEYWORDS.contains(&name) || WRITTEN.contains(&name)
}

/// What the name of a temporary begins with. Its number follows.
const TEMPORARY: &str = "temp";

/// What the name of an argument of an `eval` begins with. Its number follows.
const INPUT: &str = "input";

/// The name of the connection that step `number` of a statement makes.
pub(crate) fn temporary(number: u32) -> String {
    format!("{TEMPORARY}{number}")
}

/// What the name of the parts that the passes of a comprehension give begins with.
const PASSES: &str = "passes_";

/// The name of those of comprehension `number` of a function.
pub(crate) fn passes(number: usize) -> String {
    format!("{PASSES}{number}")
}

/// What the name of an input that a node is given once more, to name it, begins with.
const FOLLOWED: &str = "follows_";

/// The name of input `number` of those (FN-16).
pub(crate) fn followed(number: usize) -> String {
    format!("{FOLLOWED}{number}")
}

/// What the name of an argument that is worked out before its call begins with.
const AHEAD: &str = "ahead_";

/// The name of such an argument, `number` of a function.
pub(crate) fn ahead(number: usize) -> String {
    format!("{AHEAD}{number}")
}

/// What the name of an input of a `map` begins with.
const MEMBER: &str = "member";

/// The name of input `number` of the `map`s of a function: what the graph around gives,
/// and in the member what that has of it.
pub(crate) fn member(number: usize) -> String {
    format!("{MEMBER}{number}")
}

/// What the name of the Rust function of an anonymous one begins with.
const ANONYMOUS: &str = "anonymous";

/// The name of the Rust function of the anonymous function `number` in another.
pub(crate) fn anonymous(number: usize) -> String {
    format!("{ANONYMOUS}{number}")
}

/// The name of the connection of the trace that is argument `number` of an `eval`.
pub(crate) fn input(number: usize) -> String {
    format!("{INPUT}{number}")
}

/// What the name of a value that a test works out for a trace begins with.
const CELL: &str = "cell";

/// The name of such a value, `number` of the test.
pub(crate) fn cell(number: usize) -> String {
    format!("{CELL}{number}")
}

/// The start of the run at hand, in microseconds from 1970.
pub(crate) const STARTED: &str = "_started";

/// The name of each local of a body, by its place there. Two locals with one
/// HGL name are in blocks beside each other (UNIT-12), and share the Rust one.
pub(crate) fn locals<'a>(written: impl Iterator<Item = &'a str>) -> Vec<String> {
    let mut names = Names::default();
    let mut given: HashMap<&str, String> = HashMap::new();
    written
        .map(|name| {
            // LEX-1. Lowering's pack and field-loop locals start with '$'.
            // Keep the original key so a user binding with the same stem
            // gets a distinct Rust name in either declaration order.
            let rust = given
                .entry(name)
                .or_insert_with(|| names.give(name.strip_prefix('$').unwrap_or(name)));
            rust.clone()
        })
        .collect()
}

/// The name of a type that is made for the HGL name `name`: `running_sum` as
/// `RunningSum`.
pub(crate) fn type_name(name: &str) -> String {
    let words = name.split('_').filter(|word| !word.is_empty());
    words
        .flat_map(|word| {
            let (first, rest) = word.split_at(1);
            [first.to_ascii_uppercase(), rest.to_string()]
        })
        .collect()
}

/// GEN-5. Whether the declaration `id` is a candidate with a graph's or a node's body. A
/// call of its operator that selects it is a call of its own Rust function.
pub(crate) fn is_candidate(program: &Program, (module, declaration): (usize, usize)) -> bool {
    let unit = &program.modules[module];
    matches!(
        unit.declarations[declaration].kind,
        DeclarationKind::Implementation(Role::Temporal, _)
    ) && matches!(unit.phases[declaration], Some(Phase::Node | Phase::Graph))
        && unit.bodies[declaration].is_some()
}

/// FN-3, GEN-5. Whether a graph calls the declaration `id` as a Rust function: a function
/// that is a graph or a node, or such a candidate.
pub(crate) fn is_called(program: &Program, id: (usize, usize)) -> bool {
    program.modules[id.0].declarations[id.1].kind == DeclarationKind::Function(Role::Temporal)
        || is_candidate(program, id)
}

/// UNIT-7, GEN-5. Whether the function of `id` is public in its crate. A candidate is
/// selected also where its module does not export it.
pub(crate) fn is_public(program: &Program, id: (usize, usize)) -> bool {
    program.modules[id.0].declarations[id.1].exported || is_candidate(program, id)
}

/// The names that one crate has and another may use, and which crate has each.
#[derive(Debug)]
pub(crate) struct ProgramNames {
    /// UNIT-11. Resolve core once for every dependency of this program.
    pub(crate) core: Option<usize>,
    /// The crate of each module.
    pub(crate) crates: Vec<String>,
    /// The function of each function, candidate and constant, by its module and its
    /// place there. Empty for any other declaration.
    functions: Vec<Vec<String>>,
    /// The name allocated for each lowered instance, by its position.
    instances: HashMap<usize, String>,
    /// TIME-10. What the graphs give `ref` inputs that is refused. It is of the whole
    /// program too, and is asked where a graph is written.
    pub(crate) designations: Designations,
    /// What the crate of each module has names for.
    given: Vec<Names>,
    /// Each instance that is not written in the crate of its own module, with the module
    /// in whose crate it is ([`crate::homes`]).
    moved: BTreeMap<Used, usize>,
    /// Each graph and node that its module does not export and that another crate calls.
    opened: BTreeSet<Used>,
}

impl ProgramNames {
    pub(crate) fn of(lowered: &Lowered) -> Self {
        let program = lowered.program;
        let core = program.core();
        let mut instances = HashMap::new();
        let mut given = Vec::new();
        let functions = program
            .modules
            .iter()
            .enumerate()
            .map(|(index, module)| {
                let mut names = Names::default();
                let functions: Vec<_> = module
                    .declarations
                    .iter()
                    .enumerate()
                    .map(|(declaration, declared)| {
                        match matches!(
                            declared.kind,
                            DeclarationKind::Function(_)
                                | DeclarationKind::Implementation(Role::Value, _)
                                | DeclarationKind::Constant
                        ) || is_candidate(program, (index, declaration))
                        {
                            true => names.give(&declared.name),
                            false => String::new(),
                        }
                    })
                    .collect();
                // Reserve every declared name before naming GEN-2 instances.
                for (declaration, function) in functions.iter().enumerate() {
                    if !function.is_empty() {
                        for instance in lowered.instances.declared(index, declaration) {
                            let name = names.give(&format!("{function}_{}", instance.suffix));
                            instances.insert(instance.position(), name);
                        }
                    }
                }
                given.push(names);
                functions
            })
            .collect();
        Self {
            core,
            crates: crates(program.modules.iter().map(|module| module.path.as_str())),
            functions,
            instances,
            designations: Designations::of(lowered),
            given,
            moved: BTreeMap::new(),
            opened: BTreeSet::new(),
        }
    }

    /// Writes `instance` of the function `id` in the crate of the module `home`, under a
    /// name that says which module it comes from.
    pub(crate) fn rehome(
        &mut self,
        program: &Program,
        id: (usize, usize),
        instance: &Instance,
        home: usize,
    ) {
        let of = program.modules[id.0].path.replace('.', "_");
        let name = format!("{of}_{}_{}", self.functions[id.0][id.1], instance.suffix);
        let name = self.given[home].give(&name);
        self.instances.insert(instance.position(), name);
        self.moved.insert(used(id, Some(instance)), home);
    }

    /// Lets the crates of other modules call `used`, which its module does not export.
    pub(crate) fn open(&mut self, used: Used) {
        self.opened.insert(used);
    }

    /// The module in whose crate `used` is written: its own, but for an instance that has
    /// left it.
    pub(crate) fn home_of(&self, used: &Used) -> usize {
        self.moved.get(used).copied().unwrap_or(used.0)
    }

    /// The same of the function `id` or its instance.
    pub(crate) fn home(&self, id: (usize, usize), instance: Option<&Instance>) -> usize {
        if instance.is_none() || self.moved.is_empty() {
            return id.0;
        }
        self.home_of(&used(id, instance))
    }

    /// The instances of other modules that the crate of the module `home` has.
    pub(crate) fn moved_to(&self, home: usize) -> impl Iterator<Item = &Used> {
        let moved = self.moved.iter();
        moved.filter_map(move |(used, &to)| (to == home).then_some(used))
    }

    /// Whether another crate calls the function `id` or its instance, though its module
    /// does not export it.
    pub(crate) fn is_opened(&self, id: (usize, usize), instance: Option<&Instance>) -> bool {
        !self.opened.is_empty() && self.opened.contains(&used(id, instance))
    }

    /// UNIT-12. The path of the function `id` or its instance in the crate of the module
    /// `caller`. Qualify calls even inside the generated tests module.
    pub(crate) fn path(
        &self,
        caller: usize,
        id: (usize, usize),
        instance: Option<&Instance>,
    ) -> String {
        let home = self.home(id, instance);
        let root = if caller == home {
            "crate".into()
        } else {
            format!("::{}", self.crates[home])
        };
        format!("{root}::{}", self.function(id, instance))
    }

    /// The wiring function of a declaration or its concrete instance.
    pub(crate) fn function(
        &self,
        (module, declaration): (usize, usize),
        instance: Option<&Instance>,
    ) -> &str {
        match instance {
            Some(instance) => &self.instances[&instance.position()],
            None => &self.functions[module][declaration],
        }
    }
}

/// What names the function `id` or its instance as a piece of the program.
fn used((module, declaration): (usize, usize), instance: Option<&Instance>) -> Used {
    let suffix = instance.map(|instance| instance.suffix.clone());
    (module, declaration, suffix)
}

/// The crate of each module, by its path. `.` is written `_`, and `_` is
/// written `_1`: no part of a path starts with a digit, so the path can be read
/// back, and two paths are two names. No such name ends with `_`. One that is
/// taken gets a `_` there, and so does one that differs from another in case
/// alone, which is the same directory on some systems.
pub(crate) fn crates<'a>(paths: impl Iterator<Item = &'a str>) -> Vec<String> {
    let mut taken: HashSet<String> = KEYWORDS
        .iter()
        .chain(RUST_CRATES)
        .chain(WINDOWS_DEVICES)
        .copied()
        .chain(runtime::CRATES.iter().map(|carried| carried.name))
        .chain([PROGRAM])
        .map(str::to_ascii_lowercase)
        .collect();
    paths
        .map(|path| {
            let mut name = path.replace('_', "_1").replace('.', "_");
            while !taken.insert(name.to_ascii_lowercase()) {
                name.push('_');
            }
            name
        })
        .collect()
}
