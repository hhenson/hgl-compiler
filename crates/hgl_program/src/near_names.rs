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
use std::rc::Rc;
use std::sync::Arc;

use hgl_diagnostics::nearest::{Allowance, CANDIDATE, nearest};
use hgl_diagnostics::{Among, CallNames, CallSite, Diagnostics, Location, Section, Sought};

use petgraph::Direction::Incoming;
use petgraph::graph::{DiGraph, NodeIndex};

use crate::body::terms::{Head, Literal, NameKey, Operand, Primitive, Role, Term, TypeConstructor};
use crate::body::{BodyStore, OwnerBody, OwnerId, OwnerRole, TermId, Use, walk};
use crate::candidate_options::{OperatorOptions, options_of, visible_candidates};
use crate::program::{Binding, DeclarationKind, DependentPack, OperatorRef};
use crate::types::{Detail, GenericKind, Signature, StructType, Type};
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
        callees: HashMap::new(),
        given: HashMap::new(),
        occupied: HashMap::new(),
        scopes: HashMap::new(),
        imports: None,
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
        forwarded: None,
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
        forwarded: None,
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

/// What a call gives, as far as one reading of it tells: two instances of a
/// body can spread different names (FN-19).
struct Given<T> {
    /// The names that the spreads give in that reading.
    forwarded: Option<Arc<[String]>>,
    all: Rc<HashSet<T>>,
}

impl<T> Given<T> {
    /// What the call gives where its spreads give `forwarded`, if that is the
    /// reading this is of.
    fn of(&self, forwarded: Option<&Arc<[String]>>) -> Option<Rc<HashSet<T>>> {
        let same = match (&self.forwarded, forwarded) {
            (Some(known), Some(asked)) => Arc::ptr_eq(known, asked),
            (None, None) => true,
            _ => false,
        };
        same.then(|| self.all.clone())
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
    /// For each generic argument it writes, whether it gives one: `_` leaves
    /// it out (GEN-8).
    generics: Vec<bool>,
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

/// A function or an operator, as its calls name its parameters.
struct Callee<'a> {
    signature: &'a Signature,
    /// The signatures of an operator's candidates.
    candidates: Vec<&'a Signature>,
    options: OperatorOptions<'a>,
    /// The ordinary parameters that are no pack, by name.
    ordinary: HashMap<&'a str, usize>,
    /// Where a pack is for a function that the call is given, the parameter
    /// that takes the function (FN-8).
    function: Option<Option<usize>>,
}

impl<'a> Callee<'a> {
    /// EXPR-10: configuration names bind first, then generic value
    /// parameters, then ordinary ones.
    fn target(&self, name: &str, brace: bool) -> Option<Target<'a>> {
        let options = &self.options;
        if brace && let Some(name) = options.configuration.get(name).copied() {
            return Some(Target::Configuration(name));
        }
        if let Some(name) = options.selecting.get(name).copied() {
            return Some(Target::Generic(name));
        }
        let ordinary = self.ordinary.get(name).copied().map(Target::Parameter);
        ordinary.or_else(|| options.ordinary.get(name).copied().map(Target::Option))
    }

    /// GEN-8: the generic value parameters that the call's `<...>` gives: those
    /// before a type pack. The pack takes the rest (GEN-8b).
    fn generics(&self, given: &[bool]) -> impl Iterator<Item = Target<'a>> {
        let generics = &self.signature.generics;
        let places = self.signature.written_generics().into_iter();
        places
            .map(|index| &generics[index])
            .take_while(|one| !matches!(one.kind, GenericKind::Pack { .. }))
            .zip(given)
            .filter(|(one, given)| **given && matches!(one.kind, GenericKind::Value(_)))
            .map(|(one, _)| Target::Generic(one.name.as_str()))
    }

    /// GEN-6f: the candidate-only options that no candidate has free, once the
    /// call has given the names in `taken` and `positions` arguments without
    /// one. Each candidate takes those in its own order.
    fn options_taken(&self, taken: &HashSet<Target<'a>>, positions: usize) -> Vec<Target<'a>> {
        let mut free = HashSet::new();
        for candidate in &self.candidates {
            // The ordinary parameters match in order, a pack's among them.
            let ordinary = |signature: &'a Signature| {
                let parameters = signature.parameters.iter().enumerate();
                parameters.filter(|(_, one)| !one.configuration)
            };
            let public = ordinary(self.signature).map(|(index, _)| index);
            let shared: HashMap<usize, usize> = (ordinary(candidate))
                .map(|(index, _)| index)
                .zip(public)
                .collect();
            let left = candidate.positional_parameters().filter(|(index, one)| {
                !taken.contains(&match shared.get(index) {
                    Some(&public) => Target::Parameter(public),
                    None => Target::Option(one.name.as_str()),
                })
            });
            let own = left
                .skip(positions)
                .filter(|(index, _)| !shared.contains_key(index));
            free.extend(own.map(|(_, one)| one.name.as_str()));
        }
        let options = self.options.ordinary.iter().copied();
        options
            .filter(|name| !free.contains(name))
            .map(Target::Option)
            .collect()
    }
}

/// A callee in a view (TST-1).
type CalleeKey = (usize, usize, Option<TestCandidateScope>);

/// The search for what was meant, and what it has worked out so far.
struct Finder<'a> {
    program: &'a Program,
    allowance: &'a Allowance,
    /// Each call asked about.
    read: HashMap<CallSite, Written<'a>>,
    /// Each function and operator asked about.
    callees: HashMap<CalleeKey, Rc<Callee<'a>>>,
    /// What each such call gives its callee.
    given: HashMap<(CallSite, CalleeKey), Given<Target<'a>>>,
    /// The names that each such call gives, whatever its callee.
    occupied: HashMap<CallSite, Given<String>>,
    /// The view of each owner of such a call.
    scopes: HashMap<OwnerId, Option<TestCandidateScope>>,
    /// The imports of the program (UNIT-3).
    imports: Option<DiGraph<(), ()>>,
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
                let occupied = match call {
                    Some(call) => Some(self.occupied(*call, None)?),
                    None => None,
                };
                let names = names.iter().map(String::as_str);
                nearest(name, names, self.allowance, |near| {
                    occupied.as_ref().is_none_or(|given| !given.contains(near))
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
        if !self.importers.contains_key(&own) {
            let found = self.importers_of(own)?;
            self.importers.insert(own, found);
        }
        let importers = &self.importers[&own];
        let modules = program.modules.iter().enumerate();
        let modules =
            modules.filter(|(index, module)| !module.application && !importers.contains(index));
        let paths = modules.map(|(_, module)| module.path.as_str());
        nearest(name, paths, self.allowance, |_| true)
            .map(|near| format!("a source file declares module `{near}`"))
    }

    /// The module `own` and those that import it, themselves or through others.
    /// `None` once the allowance is spent.
    fn importers_of(&mut self, own: usize) -> Option<HashSet<usize>> {
        let (program, allowance) = (self.program, self.allowance);
        let graph = self.imports.get_or_insert_with(|| {
            let files = program.modules.iter().flat_map(|module| &module.files);
            allowance.take(files.map(|file| CANDIDATE * (1 + file.imports.len())).sum());
            crate::imports::import_graph(program)
        });
        let mut found = HashSet::from([own]);
        let mut waiting = vec![own];
        while let Some(module) = waiting.pop() {
            for importer in graph.neighbors_directed(NodeIndex::new(module), Incoming) {
                if !allowance.take(CANDIDATE) {
                    return None;
                }
                if found.insert(importer.index()) {
                    waiting.push(importer.index());
                }
            }
        }
        Some(found)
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
        let bound = if call.taken.is_some() {
            None
        } else {
            let written = self.written(call.call);
            // A spread can give the near name (FN-19).
            if written.spread && call.forwarded.is_none() {
                return None;
            }
            written.callee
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
            if call.section != Section::Arguments {
                return None;
            }
            let occupied = self.occupied(call.call, call.forwarded.as_ref())?;
            return self
                .field(read, name, |near| !occupied.contains(near))
                .map(|near| format!("{} has a field `{near}`", call.of));
        }
        let scope = self.scope(owner);
        // Of a pair of which none was chosen (FN-4), both have the name.
        let receivers: Option<Vec<_>> = callees
            .iter()
            .map(|&(module, declaration)| self.receiver((module, declaration, scope), call))
            .collect();
        let receivers = receivers?;
        let (first, _) = receivers.first()?;
        let brace = matches!(
            call.section,
            Section::Braces | Section::Configuration | Section::Options
        );
        let kind = program.modules[module].declarations[declaration].kind;
        let admits = |near: &str| {
            receivers.iter().all(|(callee, taken)| {
                callee.target(near, brace).is_some_and(|target| {
                    let stands = match (&target, call.section) {
                        (Target::Configuration(_), _) => true,
                        // These give no generic argument (GEN-8).
                        (
                            Target::Generic(_),
                            Section::Options | Section::Callback | Section::Reference,
                        ) => false,
                        // The operands give these.
                        (Target::Parameter(_), Section::Configuration) => false,
                        // A service's are its call's, and an adaptor is never
                        // called: a `bind` gives them (SVC-11).
                        (Target::Parameter(_), Section::Options) => kind.is_adaptor(),
                        (Target::Option(_), Section::Options | Section::Callback) => false,
                        _ => true,
                    };
                    stands && !taken.contains(&target)
                })
            })
        };
        let options = &first.options;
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

    /// The callee `id`, and what `call` gives it. `None` where a name in the
    /// parentheses is for the function the call is given (FN-18), and once the
    /// allowance is spent.
    fn receiver(
        &mut self,
        id: CalleeKey,
        call: &CallNames,
    ) -> Option<(Rc<Callee<'a>>, Rc<HashSet<Target<'a>>>)> {
        let callee = self.callee(id)?;
        if callee.function.is_some() && call.section == Section::Arguments {
            return None;
        }
        // A call can have many unknown names: what it gives is read once.
        let key = (call.call, id);
        if call.taken.is_none()
            && let Some(given) = self.given.get(&key)
            && let Some(given) = given.of(call.forwarded.as_ref())
        {
            return Some((callee, given));
        }
        let given = Rc::new(self.read_given(&callee, call)?);
        if call.taken.is_none() {
            let (forwarded, all) = (call.forwarded.clone(), given.clone());
            self.given.insert(key, Given { forwarded, all });
        }
        Some((callee, given))
    }

    /// What `call` gives `callee`, by name and in position.
    fn read_given(&self, callee: &Callee<'a>, call: &CallNames) -> Option<HashSet<Target<'a>>> {
        let mut taken = HashSet::new();
        let positions;
        let named = match &call.taken {
            Some((names, count)) => {
                positions = *count;
                taken.extend(names.iter().filter_map(|name| callee.target(name, false)));
                names.len()
            }
            None => {
                let written = &self.read[&call.call];
                positions = written.positions;
                let names = written.names.iter();
                taken.extend(names.filter_map(|&(brace, name)| callee.target(name, brace)));
                taken.extend(callee.generics(&written.generics));
                written.names.len()
            }
        };
        let forwarded = call.forwarded.as_deref().unwrap_or_default();
        taken.extend(
            forwarded
                .iter()
                .filter_map(|name| callee.target(name, false)),
        );
        let signatures = callee.candidates.iter().copied().chain([callee.signature]);
        let parameters: usize = signatures.map(|one| one.parameters.len()).sum();
        if !self
            .allowance
            .take(CANDIDATE * (named + forwarded.len() + parameters))
        {
            return None;
        }
        taken.extend(callee.options_taken(&taken, positions));
        // EXPR-2: the arguments with no name take the first parameters left,
        // and after the function they are the function's own (FN-18).
        let last = callee.function.flatten();
        let occupied: Vec<_> = (callee.signature.positional_parameters())
            .map(|(index, _)| index)
            .filter(|index| last.is_none_or(|last| *index <= last))
            .map(Target::Parameter)
            .filter(|target| !taken.contains(target))
            .take(positions)
            .collect();
        taken.extend(occupied);
        Some(taken)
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
    /// name nor in position. A brace entry can name one too (EXPR-10).
    fn left(&self, call: &CallNames, inputs: Vec<&str>, name: &str) -> Option<String> {
        let written = &self.read[&call.call];
        let forwarded = call.forwarded.as_deref().unwrap_or_default();
        let cost = CANDIDATE * (inputs.len() + written.names.len() + forwarded.len());
        if !self.allowance.take(cost) {
            return None;
        }
        let names = written.names.iter().map(|&(_, name)| name);
        let taken: HashSet<&str> = names.chain(forwarded.iter().map(String::as_str)).collect();
        let free = inputs.into_iter().filter(|name| !taken.contains(name));
        nearest(name, free.skip(written.positions), self.allowance, |_| true)
            .map(|near| format!("{} has a parameter `{near}`", call.of))
    }

    /// The names that the call `site` writes or its spreads give, `forwarded`:
    /// it can have many unknown names, so they are gathered once. `None` once
    /// the allowance is spent.
    fn occupied(
        &mut self,
        site: CallSite,
        forwarded: Option<&Arc<[String]>>,
    ) -> Option<Rc<HashSet<String>>> {
        let known = self.occupied.get(&site);
        if let Some(all) = known.and_then(|known| known.of(forwarded)) {
            return Some(all);
        }
        let allowance = self.allowance;
        let spread = forwarded.map_or(&[][..], |names| &**names);
        let call = self.written(site);
        if !allowance.take(CANDIDATE * (call.names.len() + spread.len())) {
            return None;
        }
        let names = call.names.iter().map(|&(_, name)| name.to_string());
        let all: Rc<HashSet<String>> = Rc::new(names.chain(spread.iter().cloned()).collect());
        let given = Given {
            forwarded: forwarded.cloned(),
            all: all.clone(),
        };
        self.occupied.insert(site, given);
        Some(all)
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

    /// The function or operator `id`, read once for each view.
    fn callee(&mut self, id: CalleeKey) -> Option<Rc<Callee<'a>>> {
        if let Some(known) = self.callees.get(&id) {
            return Some(known.clone());
        }
        let (module, declaration, scope) = id;
        let program = self.program;
        let unit = &program.modules[module];
        let Some(Detail::Callable(signature)) = unit.details.get(declaration) else {
            return None;
        };
        let kind = unit.declarations[declaration].kind;
        let candidates = if kind == DeclarationKind::Operator || kind.chooses_per_program() {
            let declared = program
                .modules
                .iter()
                .map(|module| module.declarations.len());
            self.allowance.take(declared.sum());
            let operator = OperatorRef {
                module,
                declaration,
            };
            visible_candidates(program, scope, operator)
        } else {
            Vec::new()
        };
        let parameters = signature.parameters.iter();
        let pack = (parameters.clone()).find_map(|one| unit.dependent_packs.get(&one.at));
        let function = |pack: &DependentPack| {
            let mut parameters = parameters.clone();
            parameters.position(|one| one.at == pack.function)
        };
        let ordinary = signature.positional_parameters();
        let callee = Rc::new(Callee {
            signature,
            options: options_of(signature, &candidates),
            candidates: candidates.into_iter().map(|(_, _, one)| one).collect(),
            ordinary: ordinary
                .map(|(index, one)| (one.name.as_str(), index))
                .collect(),
            function: pack.map(function),
        });
        self.callees.insert(id, callee.clone());
        Some(callee)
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
            Role::Generic => {
                let absent = matches!(body.term(input.value.term), Term::Atom(Literal::Absent));
                written.generics.push(!absent);
            }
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
