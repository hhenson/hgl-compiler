//! A named operator requirement whose candidates tie on a nullable
//! operand has no one answer (GEN-5, GEN-16), and a call does not get one
//! by reading that operand (ERR-12).
//!
//! This is part of the analyser's candidate admission. `solving` tells
//! it which requirements tie, and `candidates` asks it, before a
//! candidate's conditions are judged with operands read, which of their
//! requirements those reads may not answer.
//!
//! The question is answered with the conditions themselves. A requirement
//! does not hold for a reading where there is another reading of the same
//! call, with a `T?` of that requirement still whole, at which the
//! requirement ties and the operator's and the candidate's conditions
//! could hold if it did not.

use std::collections::HashMap;

use crate::Type;
use crate::body::Site;
use crate::body::terms::{Operand, Predicate};
use crate::declared::substitute_within;
use crate::hir;
use crate::program::{OperatorRef, Program};
use crate::types::{Argument, Signature};
use hgl_diagnostics::{Category, Location};

use super::Typer;
use super::candidates::{Given, Place};
use super::inference::{mentions, placed};
use super::operands::SourceUse;
use super::requirement_solver::Tested;
use super::requirements::{CandidateOption, category_disjunction};

/// Whether `ty` is a `T?` or holds one, as `list<str?>` does. A read of
/// a `T?` argument can change such an operand of a requirement.
pub(super) fn holds_nullable(ty: &Type) -> bool {
    ty.any_part(&|part| matches!(part, Type::Nullable(_)), &|_| false)
}

/// The generic parameters named by the operands the requirement at `node`
/// supplies. Its result arrow supplies none: a parameter named only there
/// is no operand of a tie.
fn operand_reads(program: &Program, node: &SourceUse) -> Vec<Location> {
    node.requirement_operands()
        .flat_map(|operand| operand.generic_reads(program).collect::<Vec<_>>())
        .collect()
}

fn nullable_argument(argument: &Argument) -> bool {
    matches!(argument, Argument::Type(ty) if holds_nullable(ty))
}

/// What the requirements of the conditions being judged do about ties.
#[derive(Default)]
enum Asking {
    /// The conditions of a candidate for a call. A tie is no more than a
    /// requirement that does not hold.
    #[default]
    Call,
    /// The conditions of a candidate for a requirement. A tie of one with
    /// an operand that names a parameter in `nullable`, each bound to a type that holds a
    /// `T?`, is a tie on the outer requirement's operand. A tie on a `T?`
    /// the candidate writes itself is not.
    Requirement { nullable: Vec<Location> },
    /// The same conditions at another reading, asked whether they could
    /// hold. One that ties with an operand that names a parameter in
    /// `nullable` is taken to hold. One that does not hold and names a
    /// parameter in `read`, in an operand or its arrow, is not told: the reading under judgement gives it other types.
    Proof {
        nullable: Vec<Location>,
        read: Vec<Location>,
    },
}

/// What one trial of a candidate's conditions knows of nullable ties.
#[derive(Default)]
pub(super) struct TieFrame {
    /// The requirements that do not hold for the trial's reading.
    blocked: Vec<Site>,
    asking: Asking,
    /// The requirements that tied, of those `asking` takes note of.
    tied: Vec<Site>,
}

/// What the typer knows of nullable ties.
#[derive(Default)]
pub(super) struct NullableTies {
    /// How many requirement tests so far have had no answer for a tie.
    /// Not rolled back: a test compares it before and after.
    count: u32,
    /// The requirements counted, so that a kept answer is counted again
    /// for the next candidate that asks it.
    requirements: Vec<Tested>,
    frame: TieFrame,
    /// The construct whose search for readings was last reported as too
    /// long.
    limited: Option<Location>,
}

/// What [`NullableTies::begin_requirement`] set aside for one test.
pub(super) struct RequirementScope {
    frame: TieFrame,
    count: u32,
}

impl NullableTies {
    /// Whether the requirement at `node` may not be answered for the
    /// reading being judged.
    pub(super) fn blocks(&self, node: &SourceUse) -> bool {
        self.frame.blocked.contains(&node.site())
    }

    /// Begin the test of a requirement a condition writes. The candidates
    /// it tries have conditions of their own, so this trial's frame is
    /// set aside.
    pub(super) fn begin_requirement(&mut self) -> RequirementScope {
        RequirementScope {
            frame: std::mem::take(&mut self.frame),
            count: self.count,
        }
    }

    /// End that test, and give whether it had no answer for a tie.
    pub(super) fn end_requirement(&mut self, scope: RequirementScope) -> bool {
        self.frame = scope.frame;
        let tied = self.count > scope.count;
        self.count = scope.count;
        tied
    }

    /// What the requirement at `node` comes to for the conditions being
    /// judged, given what its test came to and whether it tied.
    pub(super) fn judged(
        &mut self,
        program: &Program,
        node: &SourceUse,
        tied: bool,
        verdict: Option<bool>,
    ) -> Option<bool> {
        let names = |parameters: &[Location]| {
            node.generic_reads(program)
                .any(|at| parameters.contains(&at))
        };
        let supplies = |parameters: &[Location]| {
            operand_reads(program, node)
                .iter()
                .any(|at| parameters.contains(at))
        };
        match &self.frame.asking {
            Asking::Call => verdict,
            Asking::Requirement { nullable } => {
                if tied && supplies(nullable) {
                    self.count += 1;
                    self.frame.tied.push(node.site());
                }
                verdict
            }
            Asking::Proof { nullable, read } => {
                if tied && supplies(nullable) {
                    self.frame.tied.push(node.site());
                    Some(true)
                } else if verdict == Some(false) && names(read) {
                    None
                } else {
                    verdict
                }
            }
        }
    }

    /// The count to give [`NullableTies::answered`] once the requirement
    /// about to be tested has its candidates.
    pub(super) fn count(&self) -> u32 {
        self.count
    }

    /// Count a kept answer again where it was a tie.
    pub(super) fn kept(&mut self, key: Option<&Tested>) {
        if key.is_some_and(|key| self.requirements.contains(key)) {
            self.count += 1;
        }
    }

    /// Count a requirement that `selected` candidates answer. Several
    /// that tie on a nullable operand give it no answer, and so does a
    /// tie below it that left none. A tie below a requirement that is
    /// answered is not counted.
    pub(super) fn answered(
        &mut self,
        before: u32,
        selected: usize,
        nullable_operand: bool,
        key: Option<&Tested>,
    ) {
        let tied = match selected {
            0 => self.count > before,
            1 => false,
            _ => nullable_operand,
        };
        self.count = before + u32::from(tied);
        if let Some(key) = key.filter(|key| tied && !self.requirements.contains(key)) {
            self.requirements.push(key.clone());
        }
    }
}

/// One candidate as a call tries it, with what its conditions and the
/// operator's are judged from.
pub(super) struct CandidateTrial<'t> {
    pub(super) operator: OperatorRef,
    pub(super) public: &'t Signature,
    /// The candidate's module and declaration.
    pub(super) candidate: (usize, usize),
    /// The candidate as it is declared, and as the trial takes it.
    pub(super) declared: &'t Signature,
    pub(super) taken: &'t Signature,
    /// What the trial binds the candidate's generic parameters to.
    pub(super) generics: &'t [Argument],
    pub(super) type_packs: &'t [hir::TypePackArgument],
    pub(super) given: &'t [Given],
    pub(super) bound: &'t [Place],
    pub(super) place: Option<&'t Type>,
}

/// The ways one generic parameter of a candidate can be bound, for a
/// proof about one trial.
struct Binding {
    forms: Vec<Argument>,
    /// Per form: it holds a `T?` that the trial reads.
    nullable: Vec<bool>,
    /// Per form: the trial binds the parameter to another type.
    read: Vec<bool>,
}

impl Binding {
    fn fixed(argument: &Argument) -> Self {
        let nullable = nullable_argument(argument);
        Binding {
            forms: vec![argument.clone()],
            nullable: vec![nullable],
            read: vec![nullable],
        }
    }

    /// The readings of `whole` (ERR-12, ERR-15), where a trial that binds
    /// `taken` has one of them.
    fn readable(whole: &Argument, taken: &Argument) -> Self {
        let mut types = Vec::new();
        // The forms that hold a `T?` which `taken` is the `T` of.
        let mut stripped = Vec::new();
        if let Argument::Type(ty) = whole {
            types.push(ty.clone());
            match ty {
                Type::Nullable(value) => {
                    types.push(value.as_ref().clone());
                    stripped.push((0, value.as_ref().clone()));
                }
                Type::Result { value, .. } => {
                    types.push(value.as_ref().clone());
                    if let Type::Nullable(required) = value.as_ref() {
                        types.push(required.as_ref().clone());
                        stripped.push((0, required.as_ref().clone()));
                        stripped.push((1, required.as_ref().clone()));
                    }
                }
                _ => {}
            }
        }
        let forms: Vec<Argument> = types.into_iter().map(Argument::Type).collect();
        if !forms.contains(taken) {
            return Binding {
                forms: vec![taken.clone()],
                nullable: vec![false],
                read: vec![false],
            };
        }
        let nullable = (0..forms.len())
            .map(|form| {
                stripped
                    .iter()
                    .any(|(of, ty)| *of == form && *taken == Argument::Type(ty.clone()))
            })
            .collect();
        let read = forms.iter().map(|form| form != taken).collect();
        Binding {
            forms,
            nullable,
            read,
        }
    }
}

/// Whose condition a part of a proof is written in.
#[derive(Clone, Copy)]
enum Writer {
    Operator,
    Candidate,
}

/// A part of a condition that the connectives join: a relation, a
/// requirement, a quantifier.
#[derive(Clone)]
struct Atom {
    writer: Writer,
    node: SourceUse,
    /// The candidate's generic parameters that can change it.
    names: Vec<usize>,
    /// Where set, the atom asks whether this requirement in it ties.
    tie: Option<Site>,
}

/// A condition as its connectives join its atoms (GEN-15).
enum Formula {
    Not(Box<Formula>),
    All(Vec<Formula>),
    Any(Vec<Formula>),
    Atom(usize),
}

/// The truth values something takes over a set of readings.
#[derive(Clone, Copy)]
struct Truth {
    holds: bool,
    fails: bool,
}

/// The search would take more evaluations than one proof is given.
struct TooLong;

/// The most times one proof asks what an atom comes to at a reading. An
/// answer kept from before counts too: the branches of a search can ask
/// for those alone, without end.
const MOST_EVALUATIONS: usize = 1 << 16;

/// The conditions of one candidate trial, ready to be judged at other
/// readings of the call.
struct Proof<'t> {
    trial: &'t CandidateTrial<'t>,
    readings: Vec<Binding>,
    /// For each generic parameter of the operator, the candidate's
    /// parameters that decide it.
    decided_by: Vec<Vec<usize>>,
    laws: Vec<(Site, Option<bool>)>,
    options: Vec<CandidateOption>,
    atoms: Vec<Atom>,
    conditions: Vec<usize>,
    roots: Vec<Formula>,
    /// What each atom came to, by the forms of the parameters it names.
    told: HashMap<(usize, Vec<usize>), Truth>,
    left: usize,
}

impl<'t> Proof<'t> {
    fn new(typer: &Typer<'_>, trial: &'t CandidateTrial<'t>, readings: Vec<Binding>) -> Self {
        let program = typer.env.program;
        let decided_by = trial
            .public
            .generics
            .iter()
            .map(|generic| {
                let mut deciders = Vec::new();
                for (parameter, slot) in trial
                    .public
                    .parameters
                    .iter()
                    .zip(trial.public.candidate_parameters(trial.taken))
                {
                    let Some(declared) = slot.and_then(|slot| trial.declared.parameters.get(slot))
                    else {
                        continue;
                    };
                    if !mentions(&parameter.ty, &[generic.at]) {
                        continue;
                    }
                    for (index, own) in trial.declared.generics.iter().enumerate() {
                        if mentions(&declared.ty, &[own.at]) && !deciders.contains(&index) {
                            deciders.push(index);
                        }
                    }
                }
                deciders
            })
            .collect();
        let (module, declaration) = trial.candidate;
        let candidate = program.modules[module].declarations[declaration].requirement(program);
        let operator = program.modules[trial.operator.module].declarations
            [trial.operator.declaration]
            .requirement(program);
        let (laws, options) = match &candidate {
            Some(condition) => typer.candidate_condition_facts(trial, condition),
            None => Default::default(),
        };
        let mut proof = Proof {
            trial,
            readings,
            decided_by,
            laws,
            options,
            atoms: Vec::new(),
            conditions: Vec::new(),
            roots: Vec::new(),
            told: HashMap::new(),
            left: MOST_EVALUATIONS,
        };
        for (writer, condition) in [(Writer::Operator, operator), (Writer::Candidate, candidate)] {
            if let Some(condition) = condition {
                let root = proof.formula(program, writer, &condition);
                proof.roots.push(root);
            }
        }
        proof.conditions = (0..proof.atoms.len()).collect();
        proof
    }

    fn formula(&mut self, program: &Program, writer: Writer, node: &SourceUse) -> Formula {
        let node = node.condition_term();
        match node.predicate() {
            Some(Predicate::Not) => {
                if let Some(operand) = node.operand(Operand::Sole) {
                    return Formula::Not(Box::new(self.formula(program, writer, &operand)));
                }
            }
            // GEN-3: a disjunction of categories of one operand is one
            // question of it.
            Some(connective @ (Predicate::And | Predicate::Or))
                if category_disjunction(&node).is_none() =>
            {
                if let Some((left, right)) = node.predicate_pair() {
                    let sides = vec![
                        self.formula(program, writer, &left),
                        self.formula(program, writer, &right),
                    ];
                    return if connective == Predicate::And {
                        Formula::All(sides)
                    } else {
                        Formula::Any(sides)
                    };
                }
            }
            _ => {}
        }
        let reads: Vec<Location> = node.generic_reads(program).collect();
        let names = self.names(writer, &reads);
        self.atoms.push(Atom {
            writer,
            node,
            names,
            tie: None,
        });
        Formula::Atom(self.atoms.len() - 1)
    }

    /// The candidate's generic parameters that can change what is written
    /// by `writer` with the generic parameters `reads`.
    fn names(&self, writer: Writer, reads: &[Location]) -> Vec<usize> {
        let mut names = Vec::new();
        match writer {
            Writer::Candidate => {
                for (index, generic) in self.trial.declared.generics.iter().enumerate() {
                    if reads.contains(&generic.at) {
                        names.push(index);
                    }
                }
            }
            Writer::Operator => {
                for (generic, deciders) in self.trial.public.generics.iter().zip(&self.decided_by) {
                    if reads.contains(&generic.at) {
                        names.extend(deciders.iter().copied());
                    }
                }
            }
        }
        names.sort_unstable();
        names.dedup();
        names
    }

    /// The parameters of both declarations that `includes` says of the
    /// chosen forms of `atom`'s parameters.
    fn parameters(
        &self,
        atom: &Atom,
        chosen: &[usize],
        includes: impl Fn(&Binding, usize) -> bool,
    ) -> Vec<Location> {
        let is = |index: &usize| {
            atom.names.contains(index) && includes(&self.readings[*index], chosen[*index])
        };
        let own = self
            .trial
            .declared
            .generics
            .iter()
            .enumerate()
            .filter(|(index, _)| is(index))
            .map(|(_, generic)| generic.at);
        let public = self
            .trial
            .public
            .generics
            .iter()
            .zip(&self.decided_by)
            .filter(|(_, deciders)| deciders.iter().any(is))
            .map(|(generic, _)| generic.at);
        own.chain(public).collect()
    }

    fn evaluate(&self, typer: &mut Typer<'_>, atom: &Atom, chosen: &[usize]) -> Truth {
        let arguments: Vec<Argument> = self
            .readings
            .iter()
            .zip(chosen)
            .map(|(binding, &form)| binding.forms[form].clone())
            .collect();
        let frame = TieFrame {
            asking: Asking::Proof {
                nullable: self.parameters(atom, chosen, |binding, form| binding.nullable[form]),
                read: self.parameters(atom, chosen, |binding, form| binding.read[form]),
            },
            ..TieFrame::default()
        };
        let mark = typer.mark();
        let (held, frame) = typer.with_tie_frame(frame, |typer| match atom.writer {
            Writer::Candidate => typer.condition_part_holds(
                self.trial.candidate,
                (&arguments, self.trial.type_packs),
                (&self.laws, &self.options),
                &atom.node,
            ),
            Writer::Operator => {
                let taken = self.taken_with(&arguments);
                let public = typer.public_arguments(
                    self.trial.operator,
                    self.trial.public,
                    &taken,
                    self.trial.place,
                    self.trial.given,
                );
                typer.condition_part_holds(
                    (self.trial.operator.module, self.trial.operator.declaration),
                    (&public, &[]),
                    (&[], &[]),
                    &atom.node,
                )
            }
        });
        typer.take_back(mark, false);
        match atom.tie {
            Some(site) => {
                let holds = frame.tied.contains(&site);
                Truth {
                    holds,
                    fails: !holds,
                }
            }
            None => Truth {
                holds: held != Some(false),
                fails: held != Some(true),
            },
        }
    }

    /// The candidate as the trial takes it, but with `arguments` for its
    /// generic parameters where those differ from the trial's.
    fn taken_with(&self, arguments: &[Argument]) -> Signature {
        let own: Vec<Location> = self.trial.declared.generics.iter().map(|g| g.at).collect();
        let changed: Vec<Location> = own
            .iter()
            .zip(arguments.iter().zip(self.trial.generics))
            .filter(|(_, (now, then))| now != then)
            .map(|(at, _)| *at)
            .collect();
        let map: Vec<(Location, &Argument)> = own.iter().copied().zip(arguments).collect();
        let mut taken = self.trial.taken.clone();
        for (parameter, declared) in taken
            .parameters
            .iter_mut()
            .zip(&self.trial.declared.parameters)
        {
            if mentions(&declared.ty, &changed) {
                parameter.ty = placed(substitute_within(&declared.ty, &map), &own);
            }
        }
        taken
    }

    /// What `atom` comes to over the forms `allowed` leaves the
    /// parameters it names, those `fixed` decides aside.
    fn atom(
        &mut self,
        typer: &mut Typer<'_>,
        index: usize,
        fixed: &[Option<usize>],
        allowed: &[Vec<usize>],
    ) -> Result<Truth, TooLong> {
        let atom = self.atoms[index].clone();
        let choices: Vec<Vec<usize>> = atom
            .names
            .iter()
            .map(|&name| fixed[name].map_or_else(|| allowed[name].clone(), |form| vec![form]))
            .collect();
        let mut chosen: Vec<usize> = allowed.iter().map(|forms| forms[0]).collect();
        let mut at = vec![0; choices.len()];
        let mut truth = Truth {
            holds: false,
            fails: false,
        };
        loop {
            let key: Vec<usize> = at.iter().zip(&choices).map(|(&i, of)| of[i]).collect();
            for (&name, &form) in atom.names.iter().zip(&key) {
                chosen[name] = form;
            }
            let key = (index, key);
            self.left = self.left.checked_sub(1).ok_or(TooLong)?;
            let one = match self.told.get(&key) {
                Some(&told) => told,
                None => {
                    let told = self.evaluate(typer, &atom, &chosen);
                    self.told.insert(key, told);
                    told
                }
            };
            truth.holds |= one.holds;
            truth.fails |= one.fails;
            if truth.holds && truth.fails {
                return Ok(truth);
            }
            // The next combination, counting with one digit a parameter.
            let Some(digit) = (0..at.len()).find(|&i| at[i] + 1 < choices[i].len()) else {
                return Ok(truth);
            };
            at[..digit].fill(0);
            at[digit] += 1;
        }
    }

    fn truth(
        &mut self,
        typer: &mut Typer<'_>,
        formula: &Formula,
        fixed: &[Option<usize>],
        allowed: &[Vec<usize>],
    ) -> Result<Truth, TooLong> {
        match formula {
            Formula::Atom(index) => self.atom(typer, *index, fixed, allowed),
            Formula::Not(inner) => {
                let inner = self.truth(typer, inner, fixed, allowed)?;
                Ok(Truth {
                    holds: inner.fails,
                    fails: inner.holds,
                })
            }
            Formula::All(parts) | Formula::Any(parts) => {
                let all = matches!(formula, Formula::All(_));
                let mut joined = Truth {
                    holds: all,
                    fails: !all,
                };
                for part in parts {
                    let part = self.truth(typer, part, fixed, allowed)?;
                    if all {
                        joined.holds &= part.holds;
                        joined.fails |= part.fails;
                    } else {
                        joined.holds |= part.holds;
                        joined.fails &= part.fails;
                    }
                }
                Ok(joined)
            }
        }
    }

    /// Whether the conditions, and the atom `also` where one is given,
    /// could hold together at one reading that `allowed` leaves.
    ///
    /// Each atom is told over the readings of the parameters it names, so
    /// alternatives that each name their own cost their own readings and
    /// no more. Only a parameter that several atoms name is decided in
    /// turn, and only while the conditions could still hold.
    fn possible(
        &mut self,
        typer: &mut Typer<'_>,
        also: Option<usize>,
        fixed: &mut [Option<usize>],
        allowed: &[Vec<usize>],
    ) -> Result<bool, TooLong> {
        let roots = std::mem::take(&mut self.roots);
        let mut holds = Ok(true);
        for root in roots.iter().chain(also.map(Formula::Atom).as_ref()) {
            match self.truth(typer, root, fixed, allowed) {
                Ok(truth) if truth.holds => {}
                Ok(_) => holds = Ok(false),
                Err(long) => holds = Err(long),
            }
            if !matches!(holds, Ok(true)) {
                break;
            }
        }
        self.roots = roots;
        if !holds? {
            return Ok(false);
        }
        let mut mentioned = vec![0; self.readings.len()];
        for index in self.conditions.iter().copied().chain(also) {
            for &name in &self.atoms[index].names {
                mentioned[name] += 1;
            }
        }
        let shared = (0..mentioned.len())
            .filter(|&name| fixed[name].is_none() && allowed[name].len() > 1 && mentioned[name] > 1)
            .max_by_key(|&name| mentioned[name]);
        let Some(name) = shared else {
            return Ok(true);
        };
        let mut found = Ok(false);
        for &form in &allowed[name] {
            fixed[name] = Some(form);
            found = self.possible(typer, also, fixed, allowed);
            if !matches!(found, Ok(false)) {
                break;
            }
        }
        fixed[name] = None;
        found
    }
}

impl Typer<'_> {
    /// Run one part of a candidate's trial with `frame`, and give the
    /// frame back with what the part noted in it.
    pub(super) fn with_tie_frame<T>(
        &mut self,
        frame: TieFrame,
        trial: impl FnOnce(&mut Self) -> T,
    ) -> (T, TieFrame) {
        let outer = std::mem::replace(&mut self.nullable_ties.frame, frame);
        let result = trial(self);
        (
            result,
            std::mem::replace(&mut self.nullable_ties.frame, outer),
        )
    }

    /// The frame to judge the conditions of `trial` with. `requirement`:
    /// the candidate is tried for a requirement. `whole` is given for a
    /// trial that reads its operands: what the parameters are bound to
    /// with each argument whole, and which of them the trial may read.
    pub(super) fn tie_frame(
        &mut self,
        trial: &CandidateTrial<'_>,
        requirement: bool,
        whole: Option<(&[Argument], &[bool])>,
    ) -> TieFrame {
        if requirement {
            let own = trial
                .declared
                .generics
                .iter()
                .zip(trial.generics)
                .filter(|(_, argument)| nullable_argument(argument))
                .map(|(generic, _)| generic.at);
            let public = self.public_arguments(
                trial.operator,
                trial.public,
                trial.taken,
                trial.place,
                trial.given,
            );
            let public = trial
                .public
                .generics
                .iter()
                .zip(&public)
                .filter(|(_, argument)| nullable_argument(argument))
                .map(|(generic, _)| generic.at);
            return TieFrame {
                asking: Asking::Requirement {
                    nullable: own.chain(public).collect(),
                },
                ..TieFrame::default()
            };
        }
        TieFrame {
            blocked: whole.map_or_else(Vec::new, |whole| self.blocked_by_ties(trial, whole)),
            ..TieFrame::default()
        }
    }

    /// GEN-5, GEN-16: the requirements of `trial`'s conditions that its
    /// reads may not answer.
    fn blocked_by_ties(
        &mut self,
        trial: &CandidateTrial<'_>,
        (whole, readable): (&[Argument], &[bool]),
    ) -> Vec<Site> {
        let readings: Vec<Binding> = trial
            .generics
            .iter()
            .enumerate()
            .map(|(index, taken)| match whole.get(index) {
                Some(whole) if readable.get(index) == Some(&true) => {
                    Binding::readable(whole, taken)
                }
                _ => Binding {
                    forms: vec![taken.clone()],
                    nullable: vec![false],
                    read: vec![false],
                },
            })
            .collect();
        if !readings
            .iter()
            .any(|binding| binding.nullable.contains(&true))
        {
            return Vec::new();
        }
        let program = self.env.program;
        let mut proof = Proof::new(self, trial, readings);
        let requirements: Vec<(usize, SourceUse)> = proof
            .atoms
            .iter()
            .enumerate()
            .flat_map(|(index, atom)| {
                atom.node
                    .operations()
                    .filter(|node| node.predicate() == Some(Predicate::Call))
                    .map(move |node| (index, node))
            })
            .collect();
        let every: Vec<Vec<usize>> = proof
            .readings
            .iter()
            .map(|binding| (0..binding.forms.len()).collect())
            .collect();
        let mut blocked = Vec::new();
        for (index, node) in requirements {
            let atom = &proof.atoms[index];
            let writer = atom.writer;
            proof.atoms.push(Atom {
                tie: Some(node.site()),
                ..atom.clone()
            });
            let asked = proof.atoms.len() - 1;
            for name in proof.names(writer, &operand_reads(program, &node)) {
                let binding = &proof.readings[name];
                let mut allowed = every.clone();
                allowed[name].retain(|&form| binding.nullable[form]);
                if allowed[name].is_empty() {
                    continue;
                }
                let mut fixed = vec![None; allowed.len()];
                match proof.possible(self, Some(asked), &mut fixed, &allowed) {
                    Ok(false) => {}
                    Ok(true) => {
                        blocked.push(node.site());
                        break;
                    }
                    Err(TooLong) => {
                        self.report_tie_search();
                        return blocked;
                    }
                }
            }
        }
        blocked
    }

    /// A candidate tried for a requirement was not admitted. Where
    /// requirements of its own tied since the count was `before`, that is
    /// a tie of the outer requirement only if the candidate's conditions
    /// could have held but for them.
    pub(super) fn weigh_nested_ties(
        &mut self,
        trial: &CandidateTrial<'_>,
        frame: &TieFrame,
        before: u32,
    ) {
        if !matches!(frame.asking, Asking::Requirement { .. }) || frame.tied.is_empty() {
            return;
        }
        let readings: Vec<Binding> = trial.generics.iter().map(Binding::fixed).collect();
        let allowed = vec![vec![0]; readings.len()];
        let mut fixed = vec![None; readings.len()];
        let mut proof = Proof::new(self, trial, readings);
        let count = self.nullable_ties.count;
        let possible = proof.possible(self, None, &mut fixed, &allowed);
        if possible.is_err() {
            self.report_tie_search();
        }
        self.nullable_ties.count = if matches!(possible, Ok(false)) {
            before
        } else {
            count
        };
    }

    /// The compiler's own bound on a search for readings was passed, so
    /// the call is not judged.
    fn report_tie_search(&mut self) {
        if self.nullable_ties.limited == Some(self.construct) {
            return;
        }
        self.nullable_ties.limited = Some(self.construct);
        self.results.diagnostics.emit(crate::error(
            Category::Type,
            crate::codes::READING_LIMIT,
            self.construct,
            "judging whether a candidate's `requires` calls for reading these arguments \
             tries more readings of them than this compiler does for one statement"
                .to_string(),
            "GEN-5",
        ));
    }
}
