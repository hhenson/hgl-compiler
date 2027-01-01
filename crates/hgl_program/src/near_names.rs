//! The name that was probably meant, for each report of an unknown one.
//!
//! A pass that meets an unknown name says in its report what could stand
//! there ([`Diagnostic::seeking`]). That is all it does: many a report is made
//! in a reading that is taken back, and a program without an unknown name
//! must pay nothing. [`suggest`] runs once the reports are final. It gathers
//! the candidates, asks [`nearest`] for the one meant, and adds a note.
//!
//! [`Diagnostic::seeking`]: hgl_diagnostics::Diagnostic::seeking

use std::collections::{HashMap, HashSet};

use hgl_diagnostics::nearest::{Allowance, CANDIDATE, nearest};
use hgl_diagnostics::{Among, CallNames, CallSite, Diagnostics, Location, Section, Sought};

use crate::body::terms::{Head, NameKey, Operand, Primitive, Role, Term, TypeConstructor};
use crate::body::{BodyStore, OwnerBody, OwnerId, OwnerRole, TermId, Use, walk};
use crate::candidate_options::{OperatorOptions, options_of};
use crate::program::{Binding, DeclarationKind, OperatorRef};
use crate::types::{Detail, Signature, StructType, Type};
use crate::{Program, TestCandidateScope, resolve};

/// Adds to each report of an unknown name the note that says which one was
/// probably meant, where one is near. `store` is what the names of `program`
/// were resolved in ([`resolve::resolve`]).
///
/// The searches take what they cost from `allowance`, so that their cost has
/// a bound that does not depend on the program.
pub fn suggest(
    program: &Program,
    store: &BodyStore,
    allowance: &Allowance,
    diagnostics: &mut Diagnostics,
) {
    let in_scope: HashSet<Location> = diagnostics
        .as_slice()
        .iter()
        .filter(|report| {
            report
                .sought()
                .is_some_and(|sought| sought.among == Among::Scope)
        })
        .map(|report| report.primary)
        .collect();
    let found = if in_scope.is_empty() {
        HashMap::new()
    } else {
        resolve::near_in_scope(program, store, &in_scope, allowance)
    };
    let mut finder = Finder {
        program,
        allowance,
        read: HashMap::new(),
        options: HashMap::new(),
        scopes: HashMap::new(),
        importers: HashMap::new(),
    };
    diagnostics.settle_suggestions(|at, sought| {
        if sought.among == Among::Scope {
            found.get(&at).cloned()
        } else if allowance.spent() {
            None
        } else {
            finder.find(at, sought)
        }
    });
}

/// What to look among for a name that `of` has none of: `names`, each
/// `noun`, `a property`.
pub fn among_names<S: Into<String>>(
    of: impl Into<String>,
    noun: &'static str,
    names: impl IntoIterator<Item = S>,
) -> Among {
    Among::Names {
        of: of.into(),
        noun,
        names: names.into_iter().map(Into::into).collect(),
        call: None,
    }
}

/// [`among_names`], without those that the call `used` of `owner` writes: it
/// can give each once (EXPR-2).
pub fn among_unwritten<S: Into<String>>(
    of: impl Into<String>,
    noun: &'static str,
    names: impl IntoIterator<Item = S>,
    (owner, used): (OwnerId, Use),
) -> Among {
    Among::Names {
        of: of.into(),
        noun,
        names: names.into_iter().map(Into::into).collect(),
        call: Some(call_site(owner, used)),
    }
}

/// What to look among for a name that the call `used` of `owner` writes in
/// `section`, and that its callee, named `of`, has not. See
/// [`CallNames::callee`].
pub fn among_call(
    of: &str,
    callee: Option<(usize, usize)>,
    (owner, used): (OwnerId, Use),
    section: Section,
) -> Among {
    Among::Call(Box::new(CallNames {
        of: format!("`{of}`").into(),
        callee,
        call: call_site(owner, used),
        section,
        taken: None,
    }))
}

/// [`among_call`] for the arguments that a function is given by another call,
/// in a body of `owner`: `taken` are the names among them, with those it may
/// not be given, and how many have none. `of` is as the note writes it.
pub fn among_given(
    of: &str,
    callee: (usize, usize),
    owner: OwnerId,
    section: Section,
    taken: (Vec<String>, usize),
) -> Among {
    Among::Call(Box::new(CallNames {
        of: of.into(),
        callee: Some(callee),
        call: (owner.0, 0),
        section,
        taken: Some(taken),
    }))
}

/// The call `used` of `owner`, as a report names it.
pub fn call_site(owner: OwnerId, used: Use) -> CallSite {
    (owner.0, used.term.0)
}

/// What to look among for a member that a value of `ty` has not: the members
/// of the struct, the enum or the native type it is, null or not, whole
/// or not. `None` for any other type.
pub fn among_members(ty: &Type) -> Option<Among> {
    match ty {
        Type::Named {
            module,
            declaration,
            ..
        } => Some(Among::Members(*module, *declaration)),
        Type::Nullable(inner) | Type::Atomic(inner) => among_members(inner),
        _ => None,
    }
}

/// What a call writes.
#[derive(Default)]
struct Written<'a> {
    /// The names of its arguments, each with whether it is in the braces.
    names: Vec<(bool, &'a str)>,
    /// How many arguments have no name.
    positions: usize,
    /// True where a spread gives arguments too: which ones is not written.
    spread: bool,
    /// True where it writes generic arguments.
    generics: bool,
    /// The reference of its callee, if that is a name.
    callee: Option<Use>,
}

/// What a name of an argument is given to.
#[derive(PartialEq, Eq, Hash)]
enum Target<'a> {
    /// The ordinary parameter of this position.
    Parameter(usize),
    /// A configuration parameter (FN-18).
    Configuration(&'a str),
    /// A generic value parameter (GEN-8).
    Generic(&'a str),
    /// An ordinary option of a candidate alone (GEN-6).
    Option(&'a str),
}

/// A callee, and what the call has given it.
struct Receiver<'a, 'f> {
    signature: &'a Signature,
    options: &'f OperatorOptions<'a>,
    taken: HashSet<Target<'a>>,
}

impl<'a> Receiver<'a, '_> {
    /// EXPR-10: configuration names bind first, then generic value
    /// parameters, then ordinary ones.
    fn target(&self, name: &str, brace: bool) -> Option<Target<'a>> {
        let options = self.options;
        if brace && let Some(name) = options.configuration.get(name).copied() {
            return Some(Target::Configuration(name));
        }
        if let Some(name) = options.selecting.get(name).copied() {
            return Some(Target::Generic(name));
        }
        let mut ordinary = self.signature.positional_parameters();
        ordinary
            .find(|(_, parameter)| parameter.name == name)
            .map(|(index, _)| Target::Parameter(index))
            .or_else(|| options.ordinary.get(name).copied().map(Target::Option))
    }
}

/// The search for what was meant, and what it has worked out so far.
struct Finder<'a> {
    program: &'a Program,
    allowance: &'a Allowance,
    /// Each call asked about.
    read: HashMap<CallSite, Written<'a>>,
    /// The options of each operator asked about, in each view.
    options: HashMap<(usize, usize, Option<TestCandidateScope>), OperatorOptions<'a>>,
    /// The view of each owner of such a call.
    scopes: HashMap<OwnerId, Option<TestCandidateScope>>,
    /// For a module, those that import it, themselves or through others.
    importers: HashMap<usize, HashSet<usize>>,
}

impl<'a> Finder<'a> {
    /// The note for the unknown name `sought` at `at`.
    fn find(&mut self, at: Location, sought: &Sought) -> Option<String> {
        let name = &*sought.name;
        match &sought.among {
            // `resolve::near_in_scope` looks for these.
            Among::Scope => None,
            Among::Modules => self.module(at, name),
            &Among::Exports(target) => self.import(at, target, name),
            &Among::Members(module, declaration) => self.member((module, declaration), name),
            Among::Call(call) => self.argument(call, name),
            Among::Names {
                of,
                noun,
                names,
                call,
            } => {
                let allowance = self.allowance;
                let written = call.map(|call| self.written(call));
                let names = names.iter().map(String::as_str);
                nearest(name, names, allowance, |near| {
                    written.is_none_or(|call| call.names.iter().all(|&(_, name)| name != near))
                })
                .map(|near| format!("{of} has {noun} `{near}`"))
            }
        }
    }

    /// The module that has the file of `at`.
    fn module_at(&self, at: Location) -> Option<usize> {
        let mut modules = self.program.modules.iter();
        modules.position(|module| module.files.iter().any(|file| file.file == at.file))
    }

    /// UNIT-2, UNIT-14: the near one of the modules that the file of `at` can
    /// name in a `use`: no application, not its own, and none that imports its
    /// own, which would close a cycle (UNIT-3).
    fn module(&mut self, at: Location, name: &str) -> Option<String> {
        let program = self.program;
        let own = self.module_at(at)?;
        let importers = self.importers.entry(own).or_insert_with(|| {
            let mut found = HashSet::from([own]);
            loop {
                let before = found.len();
                for (index, module) in program.modules.iter().enumerate() {
                    let mut imports = module.files.iter().flat_map(|file| &file.imports);
                    if imports.any(|import| import.module.is_some_and(|of| found.contains(&of))) {
                        found.insert(index);
                    }
                }
                if found.len() == before {
                    return found;
                }
            }
        });
        let modules = program.modules.iter().enumerate();
        let modules =
            modules.filter(|(index, module)| !module.application && !importers.contains(index));
        let paths = modules.map(|(_, module)| module.path.as_str());
        nearest(name, paths, self.allowance, |_| true)
            .map(|near| format!("a source file declares module `{near}`"))
    }

    /// UNIT-2: the near one of the exports of module `target` that a `use` of
    /// the file of `at` can bind. UNIT-12: the file binds a name once, and the
    /// module declares none of its own by it.
    fn import(&self, at: Location, target: usize, name: &str) -> Option<String> {
        let own = &self.program.modules[self.module_at(at)?];
        let file = own.files.iter().find(|file| file.file == at.file)?;
        exported(self.program, target, name, self.allowance, |declared| {
            file.import(&declared.name).is_none() && !own.scope.contains_key(&declared.name)
        })
    }

    /// The near one of the members of a declaration, those of a struct's
    /// parents included (TYPE-5, TYPE-7, NATIVE-6).
    fn member(&self, (module, declaration): (usize, usize), name: &str) -> Option<String> {
        let module = &self.program.modules[module];
        let of = &module.declarations[declaration].name;
        let (noun, near) = match module.details.get(declaration)? {
            Detail::Struct(read) => ("a field", self.field(read, name, |_| true)),
            Detail::Enum(read) => {
                let names = read.members.iter().map(|member| member.name.as_str());
                ("a member", nearest(name, names, self.allowance, |_| true))
            }
            Detail::Native(native) => {
                let names = native.properties.iter().map(|one| one.name.as_str());
                ("a property", nearest(name, names, self.allowance, |_| true))
            }
            _ => return None,
        };
        near.map(|near| format!("`{of}` has {noun} `{near}`"))
    }

    /// The near one of a struct's fields that `admits` takes.
    fn field(
        &self,
        read: &'a StructType,
        name: &str,
        admits: impl Fn(&str) -> bool,
    ) -> Option<&'a str> {
        let names = read.members.iter().map(|member| member.name.as_str());
        nearest(name, names, self.allowance, admits)
    }

    /// The near one of the names that the call can still give its callee.
    fn argument(&mut self, call: &CallNames, name: &str) -> Option<String> {
        let program = self.program;
        let owner = OwnerId(call.call.0);
        // What the call itself writes counts only where it gives the names.
        let (bound, generics) = if call.taken.is_some() {
            (None, false)
        } else {
            let written = self.written(call.call);
            // What a spread gives is not written, and may be the near name.
            if written.spread {
                return None;
            }
            (written.callee, written.generics)
        };
        let binding = bound.and_then(|callee| program.binding_of(owner, callee));
        let callees = match (call.callee, binding) {
            (Some(callee), _) => vec![callee],
            (
                None,
                Some(Binding::Declarations {
                    module,
                    declarations,
                }),
            ) => (declarations.iter())
                .map(|&declaration| (*module, declaration))
                .collect(),
            (None, Some(&Binding::Local { at, .. })) => return self.input(call, at, name),
            (None, None) => return self.parameter(call, bound?, name),
        };
        let &(module, declaration) = callees.first()?;
        if let Some(Detail::Struct(read)) = program.modules[module].details.get(declaration) {
            let written = &self.read[&call.call];
            let free = |near: &str| written.names.iter().all(|&(_, name)| name != near);
            return (call.section == Section::Arguments)
                .then(|| self.field(read, name, free))
                .flatten()
                .map(|near| format!("{} has a field `{near}`", call.of));
        }
        let scope = self.scope(owner);
        for &callee in &callees {
            self.read_options(callee, scope);
        }
        // Of a pair (FN-4) the call may take either, and both have the name.
        let receivers: Option<Vec<Receiver<'_, '_>>> = callees
            .iter()
            .map(|&callee| self.receiver(callee, scope, call))
            .collect();
        let receivers = receivers?;
        let first = receivers.first()?;
        let brace = matches!(
            call.section,
            Section::Braces | Section::Configuration | Section::Options
        );
        let kind = program.modules[module].declarations[declaration].kind;
        let admits = |near: &str| {
            receivers.iter().all(|receiver| {
                receiver.target(near, brace).is_some_and(|target| {
                    let stands = match (&target, call.section) {
                        (Target::Configuration(_), _) => true,
                        // Its generic arguments give these already (GEN-8).
                        (
                            Target::Generic(_),
                            Section::Options | Section::Callback | Section::Reference,
                        ) => false,
                        (Target::Generic(_), _) => !generics,
                        // The operands give these.
                        (Target::Parameter(_), Section::Configuration) => false,
                        // A service's are its call's, and an adaptor is never
                        // called: a `bind` gives them (SVC-11).
                        (Target::Parameter(_), Section::Options) => kind.is_adaptor(),
                        (Target::Option(_), Section::Options | Section::Callback) => false,
                        _ => true,
                    };
                    stands && !receiver.taken.contains(&target)
                })
            })
        };
        let options = first.options;
        let ordinary = first.signature.positional_parameters();
        let names = ordinary
            .map(|(_, parameter)| parameter.name.as_str())
            .chain(options.selecting.iter().copied())
            .chain(options.ordinary.iter().copied())
            .chain(options.configuration.iter().copied().filter(|_| brace));
        let noun = if brace { "an option" } else { "a parameter" };
        nearest(name, names, self.allowance, admits)
            .map(|near| format!("{} has {noun} `{near}`", call.of))
    }

    /// The callee `id` with what `call` gives it. `None` where a name in the
    /// parentheses is for the function the call is given (FN-18).
    fn receiver(
        &self,
        id: (usize, usize),
        scope: Option<TestCandidateScope>,
        call: &CallNames,
    ) -> Option<Receiver<'a, '_>> {
        let unit = &self.program.modules[id.0];
        let Some(Detail::Callable(signature)) = unit.details.get(id.1) else {
            return None;
        };
        let parameters = &signature.parameters;
        let dependent = (parameters.iter()).find_map(|one| unit.dependent_packs.get(&one.at));
        if dependent.is_some() && call.section == Section::Arguments {
            return None;
        }
        let mut receiver = Receiver {
            signature,
            options: self.options.get(&(id.0, id.1, scope))?,
            taken: HashSet::new(),
        };
        let (names, positions): (Vec<(bool, &str)>, usize) = match &call.taken {
            Some((names, positions)) => {
                let names = names.iter().map(|name| (false, name.as_str()));
                (names.collect(), *positions)
            }
            None => {
                let written = &self.read[&call.call];
                (written.names.clone(), written.positions)
            }
        };
        // One call can have many unknown names: reading it again for each costs.
        if !self
            .allowance
            .take(CANDIDATE * (names.len() + parameters.len()))
        {
            return None;
        }
        for (brace, name) in names {
            let target = receiver.target(name, brace);
            receiver.taken.extend(target);
        }
        // EXPR-2: the arguments with no name take the first parameters left,
        // and after the function they are the function's own (FN-18).
        let last = dependent.and_then(|pack| {
            let mut parameters = parameters.iter();
            parameters.position(|one| one.at == pack.function)
        });
        let fixed = signature.positional_parameters();
        let left: Vec<usize> = fixed
            .map(|(index, _)| index)
            .filter(|index| last.is_none_or(|last| *index <= last))
            .filter(|index| !receiver.taken.contains(&Target::Parameter(*index)))
            .collect();
        // Further ones can take a candidate's options, whichever it is (GEN-6).
        if positions > left.len() {
            let ordinary = receiver.options.ordinary.iter().copied();
            receiver.taken.extend(ordinary.map(Target::Option));
        }
        let occupied = left.into_iter().take(positions);
        receiver.taken.extend(occupied.map(Target::Parameter));
        Some(receiver)
    }

    /// The near one of the inputs of the function type that the parameter
    /// declared at `at` is written with, for a call of it (FN-17).
    fn input(&self, call: &CallNames, at: Location, name: &str) -> Option<String> {
        let body = self.program.body_tree.owner(OwnerId(call.call.0));
        let parameter = (body.declaration.parameters.iter())
            .chain(&body.declaration.configuration)
            .find(|one| {
                one.parameter_name()
                    .is_some_and(|name| name.span == at.span)
            })?;
        let Term::Apply {
            head: Head::Primitive(Primitive::Type(TypeConstructor::Function(_))),
            inputs,
        } = body.term(walk::own(body, parameter.annotation?).term)
        else {
            return None;
        };
        let inputs = inputs.iter().filter_map(|input| match &input.role {
            Role::Param(name, _) => Some(name.as_ref().map_or("", |name| &*name.text)),
            _ => None,
        });
        self.left(call, inputs.collect(), name)
    }

    /// The near one of the parameters of the anonymous function `callee`, for
    /// its immediate call (FN-14).
    fn parameter(&self, call: &CallNames, callee: Use, name: &str) -> Option<String> {
        let body = self.program.body_tree.owner(OwnerId(call.call.0));
        let Term::Lambda { params, .. } = body.term(walk::ungrouped(body, callee).term) else {
            return None;
        };
        let names = params.iter().filter_map(|one| one.parameter_name());
        self.left(call, names.map(|name| &*name.text).collect(), name)
    }

    /// The near one of `inputs`, all there are, that the call gives neither by
    /// name nor in position. None of them is named in braces (EXPR-10).
    fn left(&self, call: &CallNames, inputs: Vec<&str>, name: &str) -> Option<String> {
        let written = &self.read[&call.call];
        let cost = (inputs.len() + 1) * (written.names.len() + 1);
        if call.section != Section::Arguments || !self.allowance.take(cost) {
            return None;
        }
        let taken = |near: &str| written.names.iter().any(|&(_, name)| name == near);
        let free = inputs.into_iter().filter(|name| !taken(name));
        nearest(name, free.skip(written.positions), self.allowance, |_| true)
            .map(|near| format!("{} has a parameter `{near}`", call.of))
    }

    /// What the call `site` writes.
    fn written(&mut self, site: CallSite) -> &Written<'a> {
        let body = self.program.body_tree.owner(OwnerId(site.0));
        self.read
            .entry(site)
            .or_insert_with(|| read_call(body, TermId(site.1)))
    }

    /// The candidates that a call in `owner` sees (TST-1, UNIT-14).
    fn scope(&mut self, owner: OwnerId) -> Option<TestCandidateScope> {
        if let Some(&known) = self.scopes.get(&owner) {
            return known;
        }
        let module = self.program.module_of(owner)?;
        self.allowance.take(module.declarations.len());
        let role = self.program.body_tree.owner(owner).declaration.role;
        let helper = || {
            let mut declarations = module.declarations.iter();
            declarations.any(|one| one.owner == Some(owner) && one.test_only)
        };
        let test = matches!(role, OwnerRole::Test | OwnerRole::Example) || helper();
        let scope = TestCandidateScope::of(self.program, module, test);
        self.scopes.insert(owner, scope);
        scope
    }

    /// Reads the options of the callee `id`, once for each view: those of an
    /// operator's candidates, and of a function its own.
    fn read_options(&mut self, id: (usize, usize), scope: Option<TestCandidateScope>) {
        let (program, allowance) = (self.program, self.allowance);
        let unit = &program.modules[id.0];
        let Some(Detail::Callable(public)) = unit.details.get(id.1) else {
            return;
        };
        self.options.entry((id.0, id.1, scope)).or_insert_with(|| {
            let mut candidates = Vec::new();
            let kind = unit.declarations[id.1].kind;
            if kind == DeclarationKind::Operator || kind.chooses_per_program() {
                let operator = OperatorRef {
                    module: id.0,
                    declaration: id.1,
                };
                for (module, unit) in program.modules.iter().enumerate() {
                    allowance.take(unit.declarations.len());
                    for (index, one) in unit.declarations.iter().enumerate() {
                        if matches!(one.kind.candidate(), Some((_, Some(of))) if of == operator)
                            && TestCandidateScope::sees(program, scope, module, one)
                            && let Some(Detail::Callable(signature)) = unit.details.get(index)
                        {
                            candidates.push((module, index, signature));
                        }
                    }
                }
            }
            options_of(public, &candidates)
        });
    }
}

/// UNIT-2, UNIT-3: the near one of the names that module `target` exports, of
/// a declaration that `takes` takes.
pub(crate) fn exported(
    program: &Program,
    target: usize,
    name: &str,
    allowance: &Allowance,
    takes: impl Fn(&crate::Declaration) -> bool,
) -> Option<String> {
    let module = &program.modules[target];
    let names = module.scope.keys().map(String::as_str);
    nearest(name, names, allowance, |near| {
        module
            .lookup(near)
            .any(|declared| declared.is_public() && takes(declared))
    })
    .map(|near| format!("module `{}` declares `{near}`", module.path))
}

/// Reads what the call `term` of `body` writes: its arguments, or the fields
/// of a struct's keyed braces.
fn read_call(body: &OwnerBody, term: TermId) -> Written<'_> {
    let mut written = Written::default();
    let Term::Apply { head, inputs } = body.term(term) else {
        return written;
    };
    // EXPR-9: the entries of braces, where a call has arguments.
    let keyed = matches!(head, Head::Primitive(Primitive::Aggregate(_)));
    for input in inputs {
        match &input.role {
            Role::Labelled(name) => written.names.push((false, &name.text)),
            Role::Configuration(name) => written.names.push((true, &name.text)),
            Role::Positional if keyed => {
                let pair = body.term(walk::own(body, input.value).term);
                let key = pair.operand(Operand::Key);
                let name = key.and_then(|key| walk::field_name(body, key.value));
                written.names.extend(name.map(|name| (false, &*name.text)));
            }
            Role::Positional => written.positions += 1,
            Role::Spread => written.spread = true,
            Role::Generic => written.generics = true,
            Role::Param(..) | Role::Binder | Role::Operand(_) => {}
        }
    }
    let Head::Callable(callee) = head else {
        // `quotes{path: "a"}` names its callee and does not call it.
        written.callee = Some(Use {
            term,
            at: body.term_site(term),
        });
        return written;
    };
    written.callee = Some(*callee);
    // ERR-7: `capture(total, 1)` calls its first argument with the rest. The
    // braces are its own (ERR-8).
    if matches!(
        body.term(callee.term),
        Term::Ref(NameKey::Lexical(path)) if path.len() == 1 && &*path[0].text == "capture"
    ) {
        let mut arguments = inputs.iter().filter(|one| one.role == Role::Positional);
        written.callee = arguments.next().map(|first| first.value);
        written.positions = written.positions.saturating_sub(1);
        written.names.retain(|(brace, _)| !brace);
    }
    written
}
