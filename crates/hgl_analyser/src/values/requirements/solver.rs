//! Tests named requirements and admits candidates under them, including
//! recursion, cached answers, and replay of repeats (GEN-5, GEN-10, GEN-16).

use super::*;
use std::num::NonZeroUsize;

type ReplayVerdict = (Vec<Tested>, Option<bool>);

/// How many times one operator's requirement may be under test at once.
/// Testing `requires add_(T, T)` tries the candidates of `add_`, one of
/// which may state a requirement of its own, and so on. A test that comes
/// back to a requirement still being tested does not hold
/// (`Solver::under_test`), so candidates that require each other end, and
/// a chain through distinct operators ends with the operators the program
/// declares. Types that differ at each step need not: a list's text
/// requires its element's, at any depth (FMT-5, #711), and `text<T>(T)`
/// requiring `text(list<T>)` never ends. GEN-13 bounds the instances of
/// one declaration: past this many a requirement is not told to hold or
/// not, and a call that is left unjudged for it reports the bound
/// (`generic.instance_limit`). The parser reads no deeper than 100
/// nested levels, so every list written out is within it.
const REQUIRING: usize = 128;

/// Observations a speculative read can leave behind. Replay roots and repeat
/// records are immutable and shared. Appending a record copies only handles
/// when a checkpoint still shares the list.
#[derive(Clone, Default)]
#[cfg_attr(debug_assertions, derive(Debug, PartialEq))]
struct SolverProgress {
    /// How many times a requirement's test has gone past [`REQUIRING`]
    /// in this reading. A call whose candidates cannot be told for it
    /// reports the bound (GEN-13) and is not left unjudged.
    past_requiring: u32,
    /// How many times a test of a requirement has come, with a
    /// negation on the way, back to a requirement still being tested
    /// in this reading (GEN-16). Each check that found one is not told,
    /// and its call or requirement reports `requires.cycle`; the count
    /// lets one reading hold several independent checks apart.
    cycles: u32,
    /// The requirement the whole test of requirements underway began
    /// at, with the nodes each operand is written as, kept to run the
    /// test again both ways where it meets a repeat (GEN-10, GEN-16).
    /// `None` where no test began at a call or a requirement, or where
    /// the repeat came before any requirement was tested, which flips
    /// nothing on the way.
    spec_root: Option<Rc<SpecRoot>>,
    /// Each repeat a whole test has met, with a requirement tested on
    /// the way, kept for [`Typer::flip_check`] (GEN-10, GEN-16).
    flip_records: Rc<Vec<Rc<FlipRecord>>>,
    /// Each repeat a whole test has met and left out, with the
    /// candidate and the requirements that came back to it, kept for
    /// [`Typer::cycle_note`] to name the cycle in the
    /// rejection the test reports (GEN-16).
    left_out: Rc<Vec<Rc<LeftOut>>>,
}

/// The saved progress and append positions of a speculative solver read.
pub(in crate::values) struct SolverMark {
    progress: SolverProgress,
    answered_len: Option<usize>,
    replay_len: Option<usize>,
    candidate: Option<(usize, usize)>,
}

/// The current test an admission may attribute a candidate to (GEN-16).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::values) struct AdmissionFrame(NonZeroUsize);

/// The active requirement tests, their cached answers and the records
/// used to recognize or replay a recursive test (GEN-10, GEN-13, GEN-16).
#[derive(Default)]
#[cfg_attr(debug_assertions, derive(Clone, Debug, PartialEq))]
pub(in crate::values) struct Solver {
    progress: SolverProgress,
    /// The requirements being tested, outermost first: each operator
    /// with the types it is supplied and the output asked of it. A test
    /// that comes back to one of them does not hold: see [`REQUIRING`].
    under_test: Vec<Tested>,
    /// The answers already told of requirements one call's candidates
    /// asked while being admitted: two candidates of one call can state
    /// the same requirement (Core's `collection_text_member` `T` and
    /// `T?` both ask `convert(T) -> str`), and the first answer serves
    /// the second, so a nested list's text is read once per depth
    /// (FMT-5, #711) and not once per candidate. `None` while no
    /// requirement test is underway; each test installs a fresh cache,
    /// so an answer recorded under one chain of tests is never read
    /// under another.
    admission_answered: Option<Vec<(Tested, Answered)>>,
    /// The named operator requirements being tested, the outermost
    /// first (GEN-10).
    requirements_testing: Vec<Testing>,
    /// Where the whole test of requirements now underway began: the
    /// call or the requirement that began it (GEN-16). `None` while no
    /// test is underway. A test that comes, with a negation on the way,
    /// back to a requirement still being tested reports `requires.cycle`
    /// there.
    test_root: Option<Location>,
    /// True while a call's requirements are being answered for the
    /// record ([`Typer::answers`]). A cycle met again
    /// there was reported by the test that began the whole test, or
    /// was never met because the condition never came to it, so
    /// answering reports nothing of its own (GEN-16).
    answering: bool,
    /// True while [`Typer::flip_check`] runs the whole test again each
    /// way: the runs record verdicts, force the repeat, and report
    /// nothing of their own.
    speculating: bool,
    /// While speculating, the repeat to force the other way, with the
    /// verdict to force: true for the counted way, false for the
    /// left-out way (GEN-10, GEN-16). The repeat can be met again on
    /// another way of the same test; the whole run reads one way, so
    /// each meeting is forced alike.
    flip_verdict: Option<(Tested, bool)>,
    /// While speculating, each requirement's test's verdict, with the
    /// chain of requirements it stands under, for [`Typer::flip_check`]
    /// to pair the two ways (GEN-10, GEN-16). The chain tells a
    /// requirement met twice in one run from the other: the two ways
    /// can test different requirements, and a test's worth is compared
    /// with its own other way, not with whatever ran at the same
    /// depth.
    flip_run: Option<Vec<ReplayVerdict>>,
}

impl Solver {
    /// Save the requirement observations a tentative read can change.
    pub(in crate::values) fn mark(&self) -> SolverMark {
        SolverMark {
            progress: self.progress.clone(),
            answered_len: self.admission_answered.as_ref().map(Vec::len),
            replay_len: self.flip_run.as_ref().map(Vec::len),
            candidate: self
                .requirements_testing
                .last()
                .and_then(|test| test.candidate),
        }
    }

    /// Restore the requirement observations before the tentative read.
    pub(in crate::values) fn restore(&mut self, mark: &SolverMark) {
        self.progress.clone_from(&mark.progress);
        // The scoped tests restore their outer frames before rollback.
        // Answers and replay verdicts append within those frames.
        if let Some((cache, len)) = self.admission_answered.as_mut().zip(mark.answered_len) {
            cache.truncate(len);
        }
        if let Some((verdicts, len)) = self.flip_run.as_mut().zip(mark.replay_len) {
            verdicts.truncate(len);
        }
        if let Some(test) = self.requirements_testing.last_mut() {
            test.candidate = mark.candidate;
        }
    }

    /// Number of recursion cycles found so far (GEN-16).
    pub(in crate::values) fn cycles(&self) -> u32 {
        self.progress.cycles
    }

    /// Number of tests whose recursion passed the configured bound (GEN-13).
    pub(in crate::values) fn past_requiring(&self) -> u32 {
        self.progress.past_requiring
    }

    /// The number of candidate requirements currently under test (GEN-13).
    pub(in crate::values) fn depth(&self) -> usize {
        self.under_test.len()
    }

    /// Whether the solver is replaying a recursive test in its other form.
    pub(in crate::values) fn is_speculating(&self) -> bool {
        self.speculating
    }

    fn admission_frame(&self) -> Option<AdmissionFrame> {
        NonZeroUsize::new(self.requirements_testing.len()).map(AdmissionFrame)
    }

    /// Associates the candidate with the active test owned by its admission (GEN-16).
    pub(in crate::values) fn testing_candidate(
        &mut self,
        frame: Option<AdmissionFrame>,
        candidate: (usize, usize),
    ) {
        if let Some(frame) = frame
            && frame.0.get() == self.requirements_testing.len()
        {
            self.requirements_testing[frame.0.get() - 1].candidate = Some(candidate);
        }
    }

    /// A standalone check starts with no earlier candidate rejections (GEN-16).
    pub(super) fn clear_idle_rejections(&mut self) {
        if self.requirements_testing.is_empty() {
            Rc::make_mut(&mut self.progress.left_out).clear();
        }
    }

    fn clear_repeats(&mut self) {
        self.progress.spec_root = None;
        Rc::make_mut(&mut self.progress.flip_records).clear();
        Rc::make_mut(&mut self.progress.left_out).clear();
    }

    // Replay pairs verdicts by the chain containing this test. The
    // ordinary check has no verdict log (GEN-10, GEN-16).
    fn replay_chain(&self, testing: &Testing) -> Option<Vec<Tested>> {
        self.flip_run.is_some().then(|| {
            self.requirements_testing
                .iter()
                .map(Testing::key)
                .chain([testing.key()])
                .collect()
        })
    }
}

impl<'a> Typer<'a> {
    /// Read a call's candidates with the call itself available to repeat
    /// through their requirements (GEN-5, GEN-16).
    pub(in crate::values) fn with_call_requirements<T>(
        &mut self,
        operator: OperatorRef,
        given: &[Given],
        wanted: &Wanted,
        at: Location,
        read: impl FnOnce(&mut Self, Option<AdmissionFrame>) -> T,
    ) -> T {
        self.with_requirement_root(at, |typer| {
            let step = typer.call_step(operator, given, wanted, at);
            let pushed = step
                .map(|step| typer.solver.requirements_testing.push(step))
                .is_some();
            let frame = typer.solver.admission_frame().filter(|_| pushed);
            let result = read(typer, frame);
            if pushed {
                typer.solver.requirements_testing.pop();
            }
            result
        })
    }

    /// A call owns its diagnostic site. The outermost call also owns
    /// the repeat records and compares the two replays before it reports
    /// candidate admission (GEN-10, GEN-16).
    pub(in crate::values) fn with_requirement_root<T>(
        &mut self,
        at: Location,
        read: impl FnOnce(&mut Self) -> T,
    ) -> T {
        let outer = self.solver.test_root.replace(at);
        if outer.is_none() && !self.solver.speculating {
            self.solver.clear_repeats();
        }
        let result = read(self);
        self.solver.test_root = outer;
        if outer.is_none() {
            self.flip_check(at);
        }
        result
    }

    pub(super) fn requires_told(
        &mut self,
        callee: (usize, usize),
        generics: &[Argument],
    ) -> Option<(SyntaxNode, Option<bool>, bool)> {
        self.requires_told_with_packs(callee, generics, &[], None)
    }

    /// The same check with any resolved type packs available to GEN-10
    /// quantifiers in the condition.
    pub(in crate::values) fn requires_told_with_packs(
        &mut self,
        (module, declaration): (usize, usize),
        generics: &[Argument],
        type_packs: &[hir::TypePackArgument],
        member_fault: Option<
            &std::cell::RefCell<Option<crate::values::dependent_packs::MemberFault>>,
        >,
    ) -> Option<(SyntaxNode, Option<bool>, bool)> {
        self.requires_told_with_laws(
            (module, declaration),
            generics,
            type_packs,
            member_fault,
            &[],
        )
    }

    /// GEN-3 and FN-17: test the known bindings of a callback trial.
    /// Unknown operands remain for the ordinary call check.
    pub(in crate::values) fn callback_requirement_holds(
        &mut self,
        (target, signature): ((usize, usize), &Signature),
        (bindings, defaulted): (&mut [Option<Argument>], &[usize]),
        packs: &[hir::TypePackArgument],
        argument: &dyn Fn(&Typer<'_>, usize, crate::laws::Law) -> Option<bool>,
    ) -> Option<bool> {
        let (_, condition) = required(self.env.program, target)?;
        self.apply_law_defaults(target, signature, defaulted, bindings, argument);
        let laws = crate::laws::verdicts(&condition, &|node| {
            self.law_answer(target, signature, node, argument)
        });
        let arguments: Vec<_> = signature
            .generics
            .iter()
            .zip(bindings.iter())
            .map(|(parameter, bound)| {
                bound.clone().unwrap_or_else(|| match parameter.kind {
                    GenericKind::Value(_) => Argument::Constant(unsaid()),
                    _ => Argument::Type(Type::Unknown),
                })
            })
            .collect();
        let mark = self.mark();
        let verdict = self.requires_told_with_laws(target, &arguments, packs, None, &laws);
        self.take_back(mark, false)
            .then_some(verdict)
            .flatten()
            .and_then(|(_, held, _)| held)
    }

    /// The same requirement with GEN-18 answers supplied by the call's
    /// static function arguments.
    pub(in crate::values) fn requires_told_with_laws(
        &mut self,
        (module, declaration): (usize, usize),
        generics: &[Argument],
        type_packs: &[hir::TypePackArgument],
        member_fault: Option<
            &std::cell::RefCell<Option<crate::values::dependent_packs::MemberFault>>,
        >,
        laws: &[(u32, Option<bool>)],
    ) -> Option<(SyntaxNode, Option<bool>, bool)> {
        self.requires_for_trial(
            (module, declaration),
            (generics, type_packs),
            member_fault,
            (laws, &[]),
            false,
        )
    }

    /// The same requirement at a call of a candidate, with the values
    /// the call gives its options, a default included (GEN-6).
    pub(in crate::values) fn requires_told_with_options(
        &mut self,
        (module, declaration): (usize, usize),
        (generics, type_packs): (&[Argument], &[hir::TypePackArgument]),
        laws: &[(u32, Option<bool>)],
        options: &[CandidateOption],
    ) -> Option<(SyntaxNode, Option<bool>, bool)> {
        self.requires_for_trial(
            (module, declaration),
            (generics, type_packs),
            None,
            (laws, options),
            false,
        )
    }

    /// A declaration-time member trial may compare a parameter whose
    /// identity the reflected bounds have established (GEN-3, GEN-7).
    pub(super) fn requires_for_trial(
        &mut self,
        (module, declaration): (usize, usize),
        (generics, type_packs): (&[Argument], &[hir::TypePackArgument]),
        member_fault: Option<&RefCell<Option<crate::values::dependent_packs::MemberFault>>>,
        (laws, options): (&[(u32, Option<bool>)], &[CandidateOption]),
        symbolic_member: bool,
    ) -> Option<(SyntaxNode, Option<bool>, bool)> {
        let program = self.env.program;
        let (parameters, condition) = required(program, (module, declaration))?;
        let declared = &program.modules[module].declarations[declaration];
        let file = declared.at.file;
        let own: Vec<Location> = parameters.iter().map(|generic| generic.at).collect();
        let map: Vec<(Location, &Argument)> = own.iter().copied().zip(generics).collect();
        // What a constant the condition compares with comes to, read
        // where the declaration is written (`crate::constant`). The
        // values the call gives are `generics`, each read as a value of
        // its parameter's type where the call writes it or leaves it to
        // its default.
        // Each projection reads constants and then tests the resulting
        // types with the same typer. Those borrows do not overlap.
        let typer = RefCell::new(self);
        // GEN-16: "a named operator requirement tests callability with
        // the supplied types." Each one is tested where the reading of
        // the condition comes to it, so a side the Boolean connectives
        // never reach, or an option's relation that settles the
        // condition first, tests nothing (GEN-15, GEN-6).
        let callable = |node: &SyntaxNode| -> Option<bool> {
            let start = node.span().start;
            if let Some((_, answer)) = laws.iter().find(|(at, _)| *at == start) {
                return *answer;
            }
            // GEN-10: a call in the body of an `each` or an `any` over
            // `field_types` is tested by the pack evaluator with each
            // iteration's bound operands, not here.
            if node.ancestors().any(|parent| {
                matches!(
                    parent.kind(),
                    SyntaxKind::ConstraintEach | SyntaxKind::ConstraintAny
                )
            }) {
                return None;
            }
            let read = {
                let typer = typer.borrow();
                let declared_in = &typer.env.program.modules[module];
                let written = |operand: &SyntaxNode| -> Option<Type> {
                    let start = operand.span().start;
                    let read = declared_in.written.iter().find(|written| {
                        written.at.file == file && written.at.span.start == start
                    })?;
                    let ty = placed(substitute_within(&read.ty, &map), &own);
                    whole(&ty).then_some(ty)
                };
                read_requirement(typer.env.program, declared_in, file, node, &written)
            }?;
            let (operator, operands, result) = read;
            typer
                .borrow_mut()
                .callable(operator, (file, operands), result.as_ref(), node)
        };
        let constant = |node: &SyntaxNode, ty: Option<&Type>| -> Option<ConstantValue> {
            typer.borrow().read_in(declared.at.file, node, ty).ok()
        };
        let quantified = |call: &SyntaxNode, written: &RequirementType<'_>| -> Option<bool> {
            let file = declared.at.file;
            let (operator, operands, result) =
                read_requirement(program, &program.modules[module], file, call, written)?;
            typer
                .borrow_mut()
                .callable(operator, (file, operands), result.as_ref(), call)
        };
        let unvalued = std::cell::Cell::new(false);
        let held = requires_holds(
            program,
            (module, declaration),
            generics,
            &condition,
            &Told {
                symbolic_member,
                options,
                constant: &constant,
                callable: &callable,
                quantified: &quantified,
                unvalued: &unvalued,
                type_packs,
                member_fault,
            },
        );
        Some((condition, held, unvalued.get()))
    }

    /// Each of the constraint calls `calls`, written in the `requires`
    /// of `declared` of `module`, read with `generics` for the
    /// declaration's generic parameters: the operator it names, the
    /// types it is supplied with, each with where it is written, and
    /// the type its arrow states. `None` for one that names no
    /// operator, a predicate, and for one supplied with what is no
    /// type, or with a type that is not known.
    fn requirements_read(
        &self,
        declared: &Declaration,
        parameters: &[GenericParameter],
        (module, generics): (usize, &[Argument]),
        calls: &[SyntaxNode],
    ) -> Vec<Option<Read>> {
        let program = self.env.program;
        let declared_in = &program.modules[module];
        let file = declared_in.files[declared.file].file;
        let own: Vec<Location> = parameters.iter().map(|generic| generic.at).collect();
        let map: Vec<(Location, &Argument)> = own.iter().copied().zip(generics).collect();
        // What a type written in the condition means, the declaration's
        // generic parameters in place.
        let written = |node: &SyntaxNode| -> Option<Type> {
            let start = node.span().start;
            let read = declared_in
                .written
                .iter()
                .find(|written| written.at.file == file && written.at.span.start == start)?;
            // GEN-3: `strip_null(T)` reads the resolved T without its
            // outer `?`; an unresolved T supplies no type.
            let ty = strip_null(placed(substitute_within(&read.ty, &map), &own))?;
            whole(&ty).then_some(ty)
        };
        calls
            .iter()
            .map(|call| read_requirement(program, declared_in, file, call, &written))
            .collect()
    }

    /// What answers each requirement that `declaration` of `module`
    /// states, at a call that takes it with `generics` for its generic
    /// parameters: one [`hir::Answer`] for each constraint call that
    /// holds wherever its `requires` does, in the order written.
    ///
    /// GEN-16: "a named operator requirement tests callability with the
    /// supplied types ... it is tested against the operator's value
    /// candidates, and holds where one most-specific value candidate
    /// takes the types supplied (GEN-5)". That candidate is the answer.
    /// GEN-7: where the types name a generic parameter of the
    /// declaration the call is written in, a requirement that
    /// declaration states is the answer, and what answers that is known
    /// where it is called in turn.
    ///
    /// The candidate that answers may state requirements of its own,
    /// which are answered with it. That ends: a candidate is selected
    /// only where each of its requirements was told to hold, which is
    /// tested no deeper than [`REQUIRING`].
    pub(in crate::values) fn answers(
        &mut self,
        module: usize,
        declaration: usize,
        generics: &[Argument],
    ) -> Vec<hir::Answer> {
        self.answers_for_default(module, declaration, generics, &[])
    }

    /// Also report a requirement known to fail where an inherited default
    /// actually uses it. A symbolic application can leave an answer unread.
    pub(in crate::values) fn answers_for_default(
        &mut self,
        module: usize,
        declaration: usize,
        generics: &[Argument],
        uses: &[(usize, Location)],
    ) -> Vec<hir::Answer> {
        let program = self.env.program;
        let declared_in = &program.modules[module];
        let declared = &declared_in.declarations[declaration];
        let Some(Detail::Callable(signature)) = declared_in.details.get(declaration) else {
            return Vec::new();
        };
        let Some(clause) = child(&declared.syntax, SyntaxKind::RequiresClause) else {
            return Vec::new();
        };
        let Some(condition) = clause.children().next() else {
            return Vec::new();
        };
        let mut calls = Vec::new();
        required_calls(&condition, &mut calls);
        if calls.is_empty() {
            return Vec::new();
        }
        let file = declared_in.files[declared.file].file;
        let read =
            self.requirements_read(declared, &signature.generics, (module, generics), &calls);
        let report_unmet = !uses.is_empty()
            && generics.len() == signature.generics.len()
            && generics.iter().all(resolved_default_argument);
        // GEN-16: answering re-tests each requirement, whether the
        // condition's reading came to it or not. A cycle met again
        // here was reported by the test that began the whole test, or
        // the condition never came to the requirement at all, so
        // answering reports nothing of its own. Where what an inherited
        // default uses is being checked, that is a test of its own, the
        // only check of the operator's `requires`, and reports its
        // cycle; the requirements it does not use are answered alone.
        let answering = self.solver.answering;
        let answers = read
            .into_iter()
            .enumerate()
            .map(|(index, read)| {
                self.solver.answering = answering || !uses.iter().any(|(used, _)| *used == index);
                let Some((operator, operands, result)) = read else {
                    return hir::Answer::Unread;
                };
                // Where no test is underway, the requirement answered is
                // the one the whole test began at (GEN-16); a cycle found
                // under it reports there.
                let began = self.solver.requirements_testing.is_empty();
                let rooted = began && self.solver.test_root.is_none();
                if rooted {
                    self.solver.test_root = Some(Location::new(file, calls[index].span()));
                    if !self.solver.speculating {
                        self.solver.clear_repeats();
                    }
                }
                // GEN-10: answered with the steps it was tested with. One
                // that holds by coming back through `field_types`, or
                // does not hold where the candidate is left out (GEN-16),
                // has no answer of its own to give.
                let (testing, step) = self.requirement_step(
                    operator,
                    &operands,
                    result.as_ref(),
                    &calls[index],
                    file,
                );
                let at = self.solver.test_root;
                match step {
                    Step::Hold | Step::Fail => {
                        let chain = self.solver.replay_chain(&testing);
                        self.flip_record(chain, Some(matches!(step, Step::Hold)));
                        if rooted {
                            self.solver.test_root = None;
                        }
                        self.solver.answering = answering;
                        return hir::Answer::Unread;
                    }
                    Step::Test => {}
                }
                let negated = testing.negated;
                self.solver.requirements_testing.push(testing);
                let answer = self.answer(
                    (module, declaration),
                    (index, operator),
                    (file, operands),
                    result.as_ref(),
                    negated,
                    (report_unmet, uses, &condition),
                );
                self.solver.requirements_testing.pop();
                if rooted {
                    self.solver.test_root = None;
                    // GEN-10, GEN-16: a repeat met on the way that flips
                    // a requirement tested on the way is the rejection
                    // of the whole test; the check runs where the test
                    // began.
                    self.flip_check(at.unwrap_or(Location::new(file, calls[index].span())));
                }
                self.solver.answering = answering;
                answer
            })
            .collect();
        self.solver.answering = answering;
        answers
    }

    /// What answers one requirement of `declared`, at `index` among its
    /// calls ([`Typer::answers_for_default`]).
    fn answer(
        &mut self,
        (module, declaration): (usize, usize),
        (index, operator): (usize, OperatorRef),
        (file, operands): (FileId, Vec<(SyntaxNode, Type)>),
        result: Option<&Type>,
        negated: bool,
        (report_unmet, uses, condition): (bool, &[(usize, Location)], &SyntaxNode),
    ) -> hir::Answer {
        let program = self.env.program;
        let cycles_before = self.solver.progress.cycles;
        let answered = self.answered(operator, (file, operands), result, true, negated);
        // GEN-16: a cycle found under this test is its rejection,
        // already reported where the test began: nothing answers a
        // requirement the test gives no verdict for.
        if self.solver.progress.cycles > cycles_before {
            return hir::Answer::Unread;
        }
        match answered {
            Some(Answered::Stated(index)) => hir::Answer::Stated(index),
            Some(Answered::Selected {
                module,
                declaration,
                generics,
                type_packs,
                tested,
            }) => {
                // The candidate's own requirements are answered
                // with this one under test, as they were tested
                // when it was selected: one that comes back to it,
                // or goes past [`REQUIRING`], is not answered.
                let pushed = tested
                    .map(|tested| self.solver.under_test.push(*tested))
                    .is_some();
                let requirements = stacker::maybe_grow(RED_ZONE, STACK_GROWTH, || {
                    self.answers(module, declaration, &generics)
                });
                if pushed {
                    self.solver.under_test.pop();
                }
                hir::Answer::Candidate {
                    operator: (operator.module, operator.declaration),
                    module,
                    declaration,
                    generics,
                    type_packs,
                    requirements,
                }
            }
            Some(Answered::Unmet) if report_unmet => {
                for &(_, at) in uses.iter().filter(|(used, _)| *used == index) {
                    if !unmet_reported(self.results.diagnostics, at) {
                        let mut report = unmet(program, (module, declaration), at, condition);
                        // GEN-16: the test that began at this
                        // requirement left a candidate out as a repeat:
                        // the report names the candidate and the
                        // requirement that came back to it.
                        if let Some(note) = self.cycle_note() {
                            report = report.with_rule("GEN-3, GEN-16").with_note(note);
                        }
                        self.results.diagnostics.emit(report);
                    }
                }
                hir::Answer::Unread
            }
            Some(Answered::Unmet) | None => hir::Answer::Unread,
        }
    }

    /// Whether `operator` is callable with values of the types
    /// `operands`, to give `result` where one is stated (GEN-16).
    /// `None` when it cannot be told.
    ///
    /// A requirement names a value operation, whatever declares it:
    /// core's OPS-9 has "Addition requires a value `add_(T, T) -> T`",
    /// which a node's hook calls (FN-3), and a graph that states the
    /// same requirement may call that node's candidate. So it is tested
    /// against the operator's value candidates.
    ///
    /// Types that name a generic parameter of the declaration being
    /// read are callable where its own requirements state it (GEN-7).
    /// Otherwise, and for any other types, the operator is callable
    /// when one most-specific value candidate admits them (GEN-5). So a
    /// candidate that takes every admitted type answers for a generic
    /// parameter. Under OPS-12, `eq_` instead needs the operation stated.
    ///
    /// GEN-10: "Where testing a named operator requirement comes,
    /// through this view and with no negation on the way, to the same
    /// requirement of the same types, it holds there". `site` is the
    /// constraint call that states the requirement.
    pub(in crate::values) fn callable(
        &mut self,
        operator: OperatorRef,
        supplied: (FileId, Vec<(SyntaxNode, Type)>),
        result: Option<&Type>,
        site: &SyntaxNode,
    ) -> Option<bool> {
        // Where no test is underway, this requirement begins the whole
        // test, and a cycle found under it reports here (GEN-16), not at
        // a requirement tested on the way. A call that began the test
        // has set `test_root` to its own site, which then wins.
        let began = self.solver.requirements_testing.is_empty();
        let rooted = began && self.solver.test_root.is_none();
        if rooted {
            self.solver.test_root = Some(Location::new(supplied.0, site.span()));
            // A whole test begun here starts with nothing kept of an
            // earlier one (GEN-10, GEN-16).
            if !self.solver.speculating {
                self.solver.clear_repeats();
            }
        }
        let cycles_before = self.solver.progress.cycles;
        let (testing, step) =
            self.requirement_step(operator, &supplied.1, result, site, supplied.0);
        // Where a repeat flips a requirement, the whole test reports
        // here (GEN-10, GEN-16).
        let at = self
            .solver
            .test_root
            .unwrap_or(Location::new(supplied.0, site.span()));
        let chain = self.solver.replay_chain(&testing);
        match step {
            Step::Hold => {
                self.flip_record(chain, Some(true));
                if rooted {
                    self.solver.test_root = None;
                }
                return Some(true);
            }
            Step::Fail => {
                self.flip_record(chain, Some(false));
                if rooted {
                    self.solver.test_root = None;
                }
                return Some(false);
            }
            Step::Test => {}
        }
        let negated = testing.negated;
        self.solver.requirements_testing.push(testing);
        let answered = self.answered(operator, supplied, result, true, negated);
        self.solver.requirements_testing.pop();
        if rooted {
            self.solver.test_root = None;
            // GEN-10, GEN-16: a repeat met on the way that flips a
            // requirement tested on the way is the rejection of the
            // whole test; the check runs where the test began.
            self.flip_check(at);
        }
        // GEN-16: a cycle found under this test, its own repeat
        // included, leaves it untold: the requirements give no one
        // answer, and `requires.cycle` already reports it where the
        // whole test began. A repeat with no `!` on the way keeps the
        // #1073 verdict.
        let verdict = if self.solver.progress.cycles > cycles_before {
            None
        } else {
            answered.map(|answered| !matches!(answered, Answered::Unmet))
        };
        self.flip_record(chain, verdict);
        verdict
    }

    /// A speculating run records each requirement test's verdict, with
    /// the chain of requirements it stands under, for
    /// [`Typer::flip_check`] to pair the two ways (GEN-10, GEN-16).
    /// `None` is a test no verdict was told of.
    fn flip_record(&mut self, chain: Option<Vec<Tested>>, verdict: Option<bool>) {
        if let (Some(run), Some(chain)) = (&mut self.solver.flip_run, chain) {
            run.push((chain, verdict));
        }
    }

    /// GEN-10, GEN-16: where a test of a requirement comes, with no `!`
    /// on the way, back to a candidate whose `requires` it is already
    /// testing with the same types, and a requirement was tested on the
    /// way, the whole test is run again with the repeat left out and
    /// with it counted. Where a requirement's test holds with the
    /// repeat left out and does not hold with it counted, the program
    /// rejects as under a negation, with `requires.cycle` at the call
    /// or the requirement that began the whole test, `at`; nothing is
    /// reported where no test flips so, or where the repeat met no
    /// requirement tested on the way.
    fn flip_check(&mut self, at: Location) {
        if self.solver.speculating {
            return;
        }
        let Some(root) = self.solver.progress.spec_root.clone() else {
            return;
        };
        let records = std::mem::take(&mut self.solver.progress.flip_records);
        for record in records.iter() {
            let left_out = self.flip_run(&root, record.key.clone(), false);
            let counted = self.flip_run(&root, record.key.clone(), true);
            if !record.flips(&left_out, &counted) {
                continue;
            }
            self.solver.progress.cycles += 1;
            if !cycle_reported(self.results.diagnostics, at) {
                let rule = if record.through_fields {
                    "GEN-10"
                } else {
                    "GEN-16"
                };
                self.results.diagnostics.emit(cycle_flip(
                    self.env.program,
                    record.key.0,
                    at,
                    Some(record.site),
                    rule,
                ));
            }
            // One repeat flipped is the rejection; the others' checks
            // report nothing more.
            break;
        }
    }

    /// One run of the whole test for [`Typer::flip_check`]: the
    /// requirement it began at, with the repeat under check forced the
    /// way `forced` says — true for the counted way, false for the
    /// left-out way. The run reports and keeps nothing of its own:
    /// what it read is taken back, and only the recorded verdicts
    /// ([`Typer::flip_record`]) come out of it.
    fn flip_run(&mut self, root: &SpecRoot, repeat: Tested, forced: bool) -> Vec<ReplayVerdict> {
        let mark = self.mark();
        let speculating = self.solver.speculating;
        let answering = self.solver.answering;
        let rereads = self.rereads;
        let spent = self.spent;
        self.solver.speculating = true;
        self.solver.answering = false;
        self.solver.flip_verdict = Some((repeat, forced));
        self.solver.flip_run = Some(Vec::new());
        let root_testing = Testing {
            operator: root.operator,
            operands: root.operands.iter().map(|(_, ty)| ty.clone()).collect(),
            result: root.result.clone(),
            site: root.site,
            through_fields: false,
            negated: false,
            candidate: None,
        };
        // The run begins where the test began; the repeat under check
        // comes back to this first test or to one below it, and is
        // forced where it does ([`Typer::requirement_step`]).
        let root_key = root_testing.key();
        self.solver.requirements_testing.push(root_testing);
        let answered = self.answered(
            root.operator,
            (root.file, root.operands.clone()),
            root.result.as_ref(),
            true,
            false,
        );
        self.solver.requirements_testing.pop();
        self.flip_record(
            Some(vec![root_key]),
            answered
                .as_ref()
                .map(|answered| !matches!(answered, Answered::Unmet)),
        );
        let run = self.solver.flip_run.take().unwrap_or_default();
        self.solver.flip_verdict = None;
        self.solver.speculating = speculating;
        self.solver.answering = answering;
        self.rereads = rereads;
        self.spent = spent;
        self.take_back(mark, false);
        debug_assert!(self.solver.requirements_testing.is_empty());
        debug_assert!(self.solver.under_test.is_empty());
        run
    }

    /// The step a requirement at `site` adds to those being tested, and
    /// whether it holds there without a test: GEN-10, one that comes back
    /// to a requirement still being tested through `field_types`, with
    /// no `!` on the way, holds there; GEN-16, any other repeat with no
    /// `!` on the way does not hold there, the candidate left out, which
    /// [`Typer::answered`] tells. Answering a call's requirements takes
    /// the same steps as testing them did, so a candidate tested to hold
    /// is the one answered (#1073).
    ///
    /// GEN-16: where the test comes back with a `!` on the way, a `!`
    /// that the repeat or any requirement between the two tests stands
    /// under, the requirements give no one answer, and the program
    /// rejects with `requires.cycle` at the call or the requirement
    /// that began the whole test, not at one tested on the way.
    ///
    /// GEN-10, GEN-16: a repeat with a requirement tested on the way is
    /// kept ([`FlipRecord`]) for [`Typer::flip_check`], which runs the
    /// whole test again with the repeat forced the other way: a
    /// speculating run forces each meeting of the repeat under check,
    /// and reports and keeps nothing of its own.
    fn requirement_step(
        &mut self,
        operator: OperatorRef,
        operands: &[(SyntaxNode, Type)],
        result: Option<&Type>,
        site: &SyntaxNode,
        file: FileId,
    ) -> (Testing, Step) {
        let requested = self.requested_result(operator, operands, result);
        let testing = Testing {
            operator,
            operands: operands.iter().map(|(_, ty)| ty.clone()).collect(),
            // GEN-8: the output the call asks for, with the operator's
            // defaults in place, as `answered` tells a return by: `spin(Row)`
            // and `spin(Row) -> str` are one requirement where the default
            // gives `str`.
            result: requested.clone().flatten(),
            site: Location::new(file, site.span()),
            through_fields: site.ancestors().any(|node| over_fields(&node)),
            negated: site
                .ancestors()
                .take_while(|node| node.kind() != SyntaxKind::RequiresClause)
                .any(|node| node.kind() == SyntaxKind::ConstraintNot),
            candidate: None,
        };
        // A requirement no call meets, an arrow the call does not give,
        // holds through no cycle: [`Typer::answered`] tells it unmet.
        let repeated = (requested.is_some()).then(|| {
            self.solver
                .requirements_testing
                .iter()
                .rposition(|earlier| earlier.same_requirement(&testing))
        });
        let Some(earlier) = repeated.flatten() else {
            if self.solver.progress.spec_root.is_none()
                && self.solver.requirements_testing.is_empty()
            {
                // The requirement the whole test began at: the run of it
                // again at a repeat starts here (GEN-10, GEN-16).
                self.solver.progress.spec_root = Some(Rc::new(SpecRoot {
                    operator,
                    file,
                    operands: operands.to_vec(),
                    result: testing.result.clone(),
                    site: testing.site,
                }));
            }
            return (testing, Step::Test);
        };
        // The steps of the cycle: those tested after the test it comes
        // back to, and the repeat itself. GEN-16 reads a `!` that any
        // of them stands under: from the repeated candidate's `requires`
        // to the repeat. A `!` over the test it comes back to itself is
        // not on that way: what that test is worth is settled before
        // the cycle begins.
        let (negated, through_fields) = {
            let cycle_steps = self.solver.requirements_testing[earlier + 1..]
                .iter()
                .chain([&testing]);
            (
                cycle_steps.clone().any(|step| step.negated),
                cycle_steps.clone().any(|step| step.through_fields),
            )
        };
        // A speculating run forces each repeat under check the other
        // way: the left-out repeat counts, the counted one is left out
        // (GEN-10, GEN-16). The repeat can be met again on another way
        // of the same test; the whole run reads one way, so each
        // meeting is forced alike.
        let key = (operator, testing.operands.clone(), testing.result.clone());
        if let Some((forced_key, forced_holds)) = self.solver.flip_verdict.as_ref()
            && *forced_key == key
        {
            return (
                testing,
                if *forced_holds {
                    Step::Hold
                } else {
                    Step::Fail
                },
            );
        }
        // GEN-16: with a `!` on the way, the program rejects where the
        // whole test began. The test that began it is not told, so it
        // reports the cycle and no verdict of its own.
        if negated {
            self.solver.progress.cycles += 1;
            // GEN-16: answering re-tests requirements the condition's
            // reading never came to, and reports nothing of its own.
            if !self.solver.answering {
                let at = self
                    .solver
                    .test_root
                    .unwrap_or(self.solver.requirements_testing[0].site);
                if !cycle_reported(self.results.diagnostics, at) {
                    self.results.diagnostics.emit(cycle(
                        self.env.program,
                        operator,
                        at,
                        Some(testing.site),
                    ));
                }
            }
            return (testing, Step::Test);
        }
        // GEN-10: through `field_types` with no `!` on the way, it holds
        // there. GEN-16: any other repeat does not hold there: the
        // candidate is left out, and [`Typer::answered`] tells the
        // requirement unmet, or a requirement the declaration states
        // (GEN-7) answers it. Either way, a repeat with a requirement
        // tested on the way may flip that requirement's test, which
        // [`Typer::flip_check`] rejects where it does.
        let step = if through_fields {
            Step::Hold
        } else {
            Step::Test
        };
        // GEN-16: the candidate is left out here, whether or not a
        // requirement was tested on the way. A rejection the test
        // reports names the candidate and the requirements from its
        // `requires` back to it ([`Typer::cycle_note`]); the record is
        // kept like a flip's, and nothing is reported of its own.
        if !self.solver.speculating
            && !self.solver.answering
            && !through_fields
            && !self
                .solver
                .progress
                .left_out
                .iter()
                .any(|record| record.key == key)
        {
            Rc::make_mut(&mut self.solver.progress.left_out).push(Rc::new(LeftOut {
                key: key.clone(),
                candidate: self.solver.requirements_testing[earlier].candidate,
                steps: self.solver.requirements_testing[earlier + 1..]
                    .iter()
                    .map(Testing::key)
                    .chain([testing.key()])
                    .collect(),
            }));
        }
        if !self.solver.speculating
            && !self.solver.answering
            && !self.solver.requirements_testing[earlier + 1..].is_empty()
            && !self
                .solver
                .progress
                .flip_records
                .iter()
                .any(|record| record.key == key)
        {
            Rc::make_mut(&mut self.solver.progress.flip_records).push(Rc::new(FlipRecord {
                key,
                site: testing.site,
                through_fields,
                depth: earlier + 1,
            }));
        }
        (testing, step)
    }

    /// The step a call adds to the tests underway: its own test of its
    /// operator (GEN-16: a repeat may come back to a candidate whose
    /// `requires` is already being tested, "for a call or for a
    /// requirement"). The types it supplies stand in the operator's
    /// parameter order, a configuration parameter aside, and the output
    /// it asks for is read with its written generic values and its
    /// place taking part (GEN-8), keyed as [`Typer::answered`] keys a
    /// requirement by. `None` where the call meets no candidate at
    /// all, which no requirement repeats (GEN-5).
    fn call_step(
        &mut self,
        operator: OperatorRef,
        given: &[Given],
        wanted: &Wanted,
        site: Location,
    ) -> Option<Testing> {
        let Some(Detail::Callable(public)) = self.env.program.modules[operator.module]
            .details
            .get(operator.declaration)
        else {
            return None;
        };
        // What the call writes of the operator's generics (GEN-8): a
        // type, or a constant of the parameter's type.
        let mut found: Vec<Option<Argument>> = vec![None; public.generics.len()];
        for argument in given {
            let Some(index) = argument.key.generic_parameter(public) else {
                continue;
            };
            found[index] = Some(match &public.generics[index].kind {
                GenericKind::Type => Argument::Type(argument.ty().clone()),
                GenericKind::Value(ty) => {
                    let value = self
                        .given_constant(&argument.node, Some(ty))
                        .unwrap_or(ConstantValue::Unknown);
                    Argument::Constant(Constant {
                        text: crate::values::constants::constant_text(&argument.node),
                        value,
                    })
                }
                GenericKind::Pack { .. } | GenericKind::Plain => continue,
            });
        }
        let said = found.iter().any(Option::is_some);
        // GEN-8: the place the call's output is expected at takes part
        // in the output it asks for, as an arrow does.
        from_place(public, wanted.place, &mut found);
        let supplied = crate::values::operators::public_inputs(public, given);
        let Requested {
            place: requested,
            unfit,
            ..
        } = self.request_output(
            operator,
            public,
            found,
            &supplied,
            said,
            crate::values::operators::OutputInputs::Inferred,
        );
        if unfit.is_some() {
            return None;
        }
        // GEN-10, GEN-16: the call that began the whole test is kept,
        // each operand with the node it is written as, to run the test
        // again both ways where it meets a repeat
        // ([`Typer::flip_check`]).
        if self.solver.progress.spec_root.is_none() {
            let operands = supplied
                .iter()
                .zip(&public.parameters)
                .zip(given)
                .filter(|((_, parameter), _)| !parameter.configuration)
                .filter_map(|((ty, _), argument)| ty.cloned().map(|ty| (argument.node.clone(), ty)))
                .collect();
            self.solver.progress.spec_root = Some(Rc::new(SpecRoot {
                operator,
                file: site.file,
                operands,
                result: requested
                    .clone()
                    .or_else(|| wanted.place.cloned())
                    .or_else(|| fixed_result(self.env.program, operator)),
                site,
            }));
        }
        Some(Testing {
            operator,
            // A configuration parameter is no operand, as it is not of
            // a requirement (GEN-16).
            operands: supplied
                .into_iter()
                .zip(&public.parameters)
                .filter(|(_, parameter)| !parameter.configuration)
                .filter_map(|(ty, _)| ty.cloned())
                .collect(),
            result: requested
                .or_else(|| wanted.place.cloned())
                .or_else(|| fixed_result(self.env.program, operator)),
            site,
            through_fields: false,
            negated: false,
            candidate: None,
        })
    }

    /// What a requirement asks of its operator's result, as the call it
    /// names would (GEN-8): the operator's result with its defaults and
    /// the types supplied in place, or the arrow where those say nothing.
    /// The outer `None` is for a requirement no call meets: an arrow the
    /// call does not give, `spin(Row) -> i64` where the default gives
    /// `str`, or a default that does not fit (GEN-13). [`Typer::answered`]
    /// tests it so.
    fn requested_result(
        &self,
        operator: OperatorRef,
        operands: &[(SyntaxNode, Type)],
        result: Option<&Type>,
    ) -> Option<Option<Type>> {
        let Some(Detail::Callable(public)) = self.env.program.modules[operator.module]
            .details
            .get(operator.declaration)
        else {
            return Some(result.cloned());
        };
        let mut found: Vec<Option<Argument>> = vec![None; public.generics.len()];
        from_place(public, result, &mut found);
        let supplied = requirement_inputs(public, operands.iter().map(|(_, ty)| ty));
        let Requested {
            place: requested,
            unfit,
            ..
        } = self.output_requested(operator, public, found, &supplied, false);
        if unfit.is_some() {
            return None;
        }
        if let (Some(requested), Some(arrow)) = (&requested, result)
            && !self.admits(arrow, requested)
        {
            return None;
        }
        Some(
            requested
                .or_else(|| result.cloned())
                .or_else(|| fixed_result(self.env.program, operator)),
        )
    }

    /// The report of a call at `at` that is left unjudged because a
    /// requirement's test went past [`REQUIRING`]: GEN-13, "an
    /// implementation has a bound on the instances of one declaration,
    /// and rejects the program where they pass it". `None` when no test
    /// has gone past it since the count was `before`.
    pub(in crate::values) fn past_requiring_since(
        &self,
        before: u32,
        at: Location,
    ) -> Option<Diagnostic> {
        (self.solver.progress.past_requiring > before).then(|| {
            error(
                Category::Type,
                codes::INSTANCE_LIMIT,
                at,
                format!(
                    "which candidate this call takes is not told: a candidate's `requires` \
                     names a call whose candidate requires another in turn, one operator's \
                     more than {REQUIRING} times over, which this compiler does not follow"
                ),
                "GEN-13",
            )
        })
    }

    /// Emits [`Typer::past_requiring_since`], once at `at`; true where
    /// it applies.
    pub(in crate::values) fn report_past_requiring(&mut self, before: u32, at: Location) -> bool {
        let Some(report) = self.past_requiring_since(before, at) else {
            return false;
        };
        // ERR-9: a construction that writes its type, `Box<i64>(x: 1)`,
        // is judged as the type and as the call, which start together.
        if !limit_reported(self.results.diagnostics, at) {
            instance_limit(&[at], report.message, self.results.diagnostics);
        }
        true
    }

    /// FMT-5 asks for the normal value conversion to `str` for a type
    /// that the native formatter does not directly format.
    pub(in crate::values) fn text_converter(
        &mut self,
        operand: SyntaxNode,
        ty: &Type,
    ) -> Result<Callee, Unconverted> {
        use Unconverted::NoCandidate;
        let program = self.env.program;
        let module = program.core().ok_or(NoCandidate)?;
        let core = &program.modules[module];
        let declaration = core
            .scope
            .get("convert")
            .ok_or(NoCandidate)?
            .iter()
            .copied()
            .find(|&index| core.declarations[index].kind == DeclarationKind::Operator)
            .ok_or(NoCandidate)?;
        let operator = OperatorRef {
            module,
            declaration,
        };
        let result = Type::Scalar(crate::Scalar::Str);
        let Answered::Selected {
            module,
            declaration,
            generics,
            type_packs,
            ..
        } = self
            .answered(
                operator,
                (self.env.file, vec![(operand, ty.clone())]),
                Some(&result),
                false,
                false,
            )
            .ok_or(Unconverted::Untold)?
        else {
            return Err(NoCandidate);
        };
        let Detail::Callable(signature) = &program.modules[module].details[declaration] else {
            return Err(NoCandidate);
        };
        let given: Vec<_> = fixed(&signature.generics).zip(&generics).collect();
        let packs = PackTypes::new(&signature.generics, &type_packs);
        let supplied = signature
            .parameters
            .iter()
            .find(|parameter| !parameter.configuration)
            .ok_or(NoCandidate)?;
        // The formatter holds the whole argument and needs the text
        // itself. Use the selected tuple types when checking that fit.
        let fits = packs
            .project(&supplied.ty, &given)
            .is_ok_and(|taken| self.admits(&taken, ty));
        let gives = signature
            .result
            .as_ref()
            .and_then(|given_result| packs.project(given_result, &given).ok());
        if !fits || gives.as_ref() != Some(&result) {
            return Err(NoCandidate);
        }
        let requirements = self.answers(module, declaration, &generics);
        Ok(Callee::Candidate {
            operator: (operator.module, operator.declaration),
            operator_generics: vec![
                Argument::Type(result.clone()),
                Argument::Type(ty.clone()),
                Argument::Type(result),
            ],
            operator_type_packs: Vec::new(),
            module,
            declaration,
            generics,
            type_packs,
            requirements,
            test_candidates: self.env.test_candidates,
        })
    }

    /// What answers a requirement that `operator` is callable with
    /// values of the types `operands`, to give `result` where one is
    /// stated: see [`Typer::callable`], which says when it holds.
    /// `None` when it cannot be told.
    fn answered(
        &mut self,
        operator: OperatorRef,
        (file, operands): (FileId, Vec<(SyntaxNode, Type)>),
        result: Option<&Type>,
        testing_requirement: bool,
        negated: bool,
    ) -> Option<Answered> {
        let own = self.stated_for();
        let generic = operands.iter().any(|(_, ty)| mentions(ty, &own))
            || result.is_some_and(|result| mentions(result, &own));
        let program = self.env.program;
        let Some(Detail::Callable(public)) = program.modules[operator.module]
            .details
            .get(operator.declaration)
        else {
            return None;
        };
        // A requirement is tested as the call it names would select
        // (GEN-8). It writes no generic argument: its arrow is what its
        // place expects, and the types it is supplied with are its
        // arguments.
        let mut found: Vec<Option<Argument>> = vec![None; public.generics.len()];
        from_place(public, result, &mut found);
        let supplied = requirement_inputs(public, operands.iter().map(|(_, ty)| ty));
        let Requested {
            place: requested,
            among,
            unfit,
            ..
        } = self.output_requested(operator, public, found, &supplied, false);
        // GEN-13: a default the call would take is not of its
        // parameter's type as these types resolve it. The call would be
        // rejected, and so the operator is not callable with them.
        if unfit.is_some() {
            return Some(Answered::Unmet);
        }
        // The arrow is what the place of the call would expect. Where
        // the operator's defaults make the call's output another type,
        // the call does not give the arrow's: with
        // `operator count<T, const mode: i64 = 0>(value: T) -> i64`,
        // `requires count(bool) -> str` holds for no candidate.
        if let (Some(requested), Some(arrow)) = (&requested, result)
            && !self.admits(arrow, requested)
        {
            return Some(Answered::Unmet);
        }
        // What the call asks of the result: with the operator's
        // defaults, or as its arrow says.
        let asked: Option<Type> = requested
            .or_else(|| result.cloned())
            .or_else(|| fixed_result(self.env.program, operator));
        if generic {
            // GEN-7: what the declaration being read states is evidence
            // for the same call: this operator, these types, and the
            // same output asked. `requires window(T) -> list<T, 5>` does
            // not say the bare `window(T)`, which asks for the
            // operator's default, is callable.
            let types: Vec<&Type> = operands.iter().map(|(_, ty)| ty).collect();
            let stated = self.requirements().into_iter().find(|requirement| {
                requirement.operator == operator
                    && requirement.operands.iter().eq(types.iter().copied())
                    && match self.asked_by(requirement) {
                        Some(None) => asked.as_ref().is_none_or(|asked| {
                            determined_public_result(public)
                                .is_some_and(|declared| self.admits(asked, &declared))
                        }),
                        Some(Some(stated)) => asked
                            .as_ref()
                            .is_none_or(|asked| self.admits(asked, &stated)),
                        None => false,
                    }
            });
            if let Some(stated) = stated {
                return Some(Answered::Stated(stated.index));
            }
        }
        // In a graph the candidates of a call are the temporal ones
        // too (GEN-5): a requirement is for the value ones.
        let mut candidates = self.value_candidates(operator);
        candidates.retain(|&(module, declaration, _)| {
            matches!(
                program.modules[module].declarations[declaration]
                    .kind
                    .candidate(),
                Some((Role::Value, _))
            )
            // GEN-16: "A candidate that marks a parameter `var`
            // (FN-15) answers no requirement: a requirement supplies
            // types, and no place."
            && !matches!(
                program.modules[module].details.get(declaration),
                Some(Detail::Callable(signature))
                    if signature.parameters.iter().any(|parameter| parameter.var)
            )
        });
        if unreadable(public, &candidates) {
            return None;
        }
        // GEN-16 and GEN-3: the requirement holds where a candidate takes
        // the types, and a candidate takes them where its own `requires`
        // holds. A test that comes back to a requirement still being
        // tested, `text(T?)` requiring `text(T)` with `bytes` for `T`
        // (#1073), finds no candidate there that is shown to take them:
        // that way does not hold. FMT-5's conversion is a call, as a named
        // one is, and not a requirement under test: the requirements of
        // its candidates are (`testing_requirement`).
        let key = testing_requirement.then(|| {
            (
                operator,
                operands
                    .iter()
                    .map(|(_, ty)| ty.clone())
                    .collect::<Vec<_>>(),
                asked.clone(),
            )
        });
        if let Some(key) = &key {
            if self.solver.under_test.contains(key) {
                return Some(Answered::Unmet);
            }
            // GEN-13: types that differ at each step, a list in a list,
            // are not a return. One operator's requirement is under test
            // no more than [`REQUIRING`] times at once; a chain through
            // as many distinct operators as the program declares is not
            // bounded here, and ends.
            let instances = self
                .solver
                .under_test
                .iter()
                .filter(|(tested, ..)| *tested == operator)
                .count();
            if instances >= REQUIRING {
                self.solver.progress.past_requiring += 1;
                return None;
            }
            // Two candidates of one call can state the same requirement:
            // the first test answers it, the second reads that answer
            // (see `admission_answered`). One the second states under a
            // negation is not read: its test must descend again, so a
            // repeat it meets on the way is seen with the negation on
            // the way (GEN-16), which the first test, unnegated, could
            // not see. `negated` is the requirement site's, as
            // [`Typer::requirement_step`] reads it: the operands alone
            // cannot say, a zero-operand requirement has none.
            if !negated
                && let Some(answer) = self
                    .solver
                    .admission_answered
                    .as_ref()
                    .and_then(|cache| cache.iter().find(|(tested, _)| *tested == *key))
                    .map(|(_, answer)| answer.clone())
            {
                return Some(answer);
            }
        }
        // Each operand as an argument in its place, of the type
        // supplied: there is no expression to read.
        let given: Vec<Given> = operands
            .into_iter()
            .enumerate()
            .map(|(position, (node, ty))| {
                let at = Location::new(file, node.span());
                let value = Expr {
                    kind: ExprKind::Unread,
                    ty,
                    at,
                    category: ValueCategory::Unsettled,
                };
                Given::read(position, node, value)
            })
            .collect();
        // A requirement writes no generic argument (GEN-16).
        let wanted = Wanted {
            place: asked.as_ref(),
            among,
            written: false,
            callback: None,
        };
        // FMT-5's conversion is a call, as a named one is: its own test
        // is a step of the tests underway, so a requirement can come
        // back to it (GEN-16).
        let step = if testing_requirement {
            None
        } else {
            self.solver
                .test_root
                .and_then(|site| self.call_step(operator, &given, &wanted, site))
        };
        let pushed = key
            .clone()
            .map(|key| self.solver.under_test.push(key))
            .is_some();
        let step = step
            .map(|step| self.solver.requirements_testing.push(step))
            .is_some();
        // Each requirement test is a frame of its own: the answers its
        // candidates' requirements get are recorded for this call and
        // not read under any other chain of tests.
        let outer_cache = key
            .as_ref()
            .map(|_| self.solver.admission_answered.replace(Vec::new()));
        // A named requirement already pushed its own test. A conversion
        // can attribute an admission only when its call pushed a test.
        let frame = self
            .solver
            .admission_frame()
            .filter(|_| testing_requirement || step);
        // Each requirement under test is a level of the typer calling
        // itself; `stacker` gives the thread more stack where it runs low.
        let (mut selected, untold) = stacker::maybe_grow(RED_ZONE, STACK_GROWTH, || {
            self.admitted_for_requirement(operator, &candidates, &given, &wanted, frame)
        });
        if let Some(outer) = outer_cache {
            self.solver.admission_answered = outer;
        }
        if pushed {
            self.solver.under_test.pop();
        }
        if step {
            self.solver.requirements_testing.pop();
        }
        if untold {
            return None;
        }
        // GEN-5: "Select exactly one most-specific admitted candidate."
        let answered = match (selected.pop(), selected.is_empty()) {
            (Some(chosen), true) if !chosen.ambiguous_reads => Answered::Selected {
                module: chosen.module,
                declaration: chosen.declaration,
                generics: chosen.generics,
                type_packs: chosen.type_packs,
                tested: key.clone().map(Box::new),
            },
            _ => Answered::Unmet,
        };
        // The answer stands for this call's other candidates that ask
        // the same requirement; it is not read elsewhere.
        if let (Some(key), Some(cache)) = (key, self.solver.admission_answered.as_mut()) {
            cache.push((key, answered.clone()));
        }
        Some(answered)
    }

    /// GEN-16: the note naming the cycle for a rejection whose whole
    /// test left a candidate out as a repeat: the candidate, and the
    /// requirements from its `requires` back to it, in order. `None`
    /// where the test met no repeat, or met one whose candidate is not
    /// known. The first repeat met is named: the one that came back to
    /// the candidate the whole test is testing, which the sketch names
    /// "the candidate being tested". The note does not say the repeat
    /// was the only cause of the rejection.
    pub(in crate::values) fn cycle_note(&self) -> Option<String> {
        let record = self.solver.progress.left_out.first()?;
        let (module, declaration) = record.candidate?;
        let Detail::Callable(signature) =
            self.env.program.modules[module].details.get(declaration)?
        else {
            return None;
        };
        let name = &self.env.program.modules[module].declarations[declaration].name;
        let step = |(operator, operands, _): &Tested| {
            let name =
                &self.env.program.modules[operator.module].declarations[operator.declaration].name;
            let operands: Vec<String> = operands.iter().map(Type::to_string).collect();
            format!("`{name}({})`", operands.join(", "))
        };
        let mut steps = record.steps.iter().map(step);
        let mut note = format!(
            "requirement cycle: `{name}{signature}` requires {}",
            steps.next()?
        );
        for step in steps {
            note.push_str(&format!(", whose candidate requires {step}"));
        }
        note.push_str(", the candidate being tested; it is left out");
        Some(note)
    }
}

/// How near the end of its stack a thread may be before a requirement's
/// test is given more ([`Typer::answered`]). A level of the test takes
/// about 35 KiB in an unoptimised build.
const RED_ZONE: usize = 256 * 1024;

/// How much more stack a thread is given where it runs low: room for
/// some dozens of levels.
const STACK_GROWTH: usize = 4 * 1024 * 1024;

/// A named operator requirement being tested (GEN-16), one step of the requirements a test has come through.
#[cfg_attr(debug_assertions, derive(Clone, Debug, PartialEq))]
struct Testing {
    /// The operator it names.
    operator: OperatorRef,
    /// The types it is supplied with.
    operands: Vec<Type>,
    /// The type its arrow states.
    result: Option<Type>,
    /// Where the requirement is written (GEN-16): a cycle reports at
    /// the requirement that began the whole test, not at one tested on
    /// the way.
    site: Location,
    /// Whether it is stated in the body of an `each` or an `any` over
    /// `field_types(S)` (GEN-10).
    through_fields: bool,
    /// Whether it is stated under a `!`.
    negated: bool,
    /// The candidate selected for it, whose `requires` is being tested
    /// (GEN-16): a repeat that comes back to it names this candidate as
    /// the one left out there. `None` until the candidate's condition
    /// is read, and where no candidate is tested for it.
    candidate: Option<(usize, usize)>,
}

impl Testing {
    /// GEN-10: "the same requirement of the same types".
    fn same_requirement(&self, other: &Testing) -> bool {
        self.operator == other.operator
            && self.operands == other.operands
            && self.result == other.result
    }

    /// The requirement this step stands for, keyed as
    /// [`Typer::answered`] keys a requirement by (GEN-16).
    fn key(&self) -> Tested {
        (self.operator, self.operands.clone(), self.result.clone())
    }
}

/// What a repeat gives a requirement's test ([`Typer::requirement_step`]):
/// the requirement holds or does not hold where it is written, without a
/// test, or the test goes on (GEN-10, GEN-16).
enum Step {
    /// The repeat holds there: the test came to it through a
    /// `field_types` view with no `!` on the way (GEN-10), or a
    /// speculating run forces the counted way.
    Hold,
    /// The repeat does not hold there: the candidate is left out, so a
    /// candidate does not answer its own requirement (GEN-16), or a
    /// speculating run forces the left-out way.
    Fail,
    /// No repeat: the requirement is tested.
    Test,
}

/// The requirement the whole test began at, kept with the nodes its
/// operands are written as, so [`Typer::flip_check`] can run the test
/// again each way (GEN-10, GEN-16).
#[cfg_attr(debug_assertions, derive(Debug, PartialEq))]
struct SpecRoot {
    /// The operator it names.
    operator: OperatorRef,
    /// The file the call or the requirement is written in.
    file: FileId,
    /// The types it is supplied with, each with the node it is written
    /// as.
    operands: Vec<(SyntaxNode, Type)>,
    /// The type its arrow states.
    result: Option<Type>,
    /// Where the call or the requirement is written.
    site: Location,
}

/// A repeat a whole test met, kept for [`Typer::flip_check`] (GEN-10,
/// GEN-16): a test that comes back to a candidate whose `requires` it
/// is already testing with the same types, with a requirement tested on
/// the way.
#[cfg_attr(debug_assertions, derive(Debug, PartialEq))]
struct FlipRecord {
    /// The repeated requirement.
    key: Tested,
    /// Where the repeat is written.
    site: Location,
    /// Whether the way to the repeat goes through a `field_types`
    /// view, where the repeat counts (GEN-10); through no view it is
    /// left out (GEN-16).
    through_fields: bool,
    /// How deep the test it comes back to stands: the count of
    /// requirements tested from the whole test's beginning to it, its
    /// own included. A requirement tested above it is not on the way
    /// to the repeat, and its flip is no rejection (GEN-10, GEN-16).
    depth: usize,
}

impl FlipRecord {
    /// GEN-10 and GEN-16 pair verdicts by their exact requirement chain.
    /// Only tests at or below the repeat's depth can flip the whole test.
    fn flips(&self, left_out: &[ReplayVerdict], counted: &[ReplayVerdict]) -> bool {
        left_out.iter().any(|(chain, verdict)| {
            chain.len() >= self.depth
                && *verdict == Some(true)
                && counted
                    .iter()
                    .any(|(other, verdict)| other == chain && *verdict == Some(false))
        })
    }
}

/// A repeat a whole test met and left out (GEN-16): the candidate being
/// tested for the repeated requirement does not answer its own
/// requirement, so it is left out there. Kept to name the candidate and
/// the requirements that came back to it in the rejection the test
/// reports ([`Typer::cycle_note`]); nothing is reported of its own.
#[cfg_attr(debug_assertions, derive(Debug, PartialEq))]
struct LeftOut {
    /// The repeated requirement.
    key: Tested,
    /// The candidate being tested for it, which the repeat leaves out.
    /// `None` where no candidate was tested for it.
    candidate: Option<(usize, usize)>,
    /// The requirements from that candidate's own `requires` down to
    /// the repeat, in order, the repeat last.
    steps: Vec<Tested>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use hgl_source::{SourceMap, Span};

    fn site() -> Location {
        let mut sources = SourceMap::new();
        Location::new(sources.add("m.hgl", "a").unwrap(), Span::new(0, 1))
    }

    fn key(declaration: usize) -> Tested {
        (
            OperatorRef {
                module: 0,
                declaration,
            },
            Vec::new(),
            None,
        )
    }

    fn testing(declaration: usize) -> Testing {
        Testing {
            operator: key(declaration).0,
            operands: Vec::new(),
            result: None,
            site: site(),
            through_fields: false,
            negated: false,
            candidate: None,
        }
    }

    // GEN-16: a discarded public check cannot supply an answer to the
    // requirement a candidate states afterward. Earlier answers still stand.
    #[test]
    fn rollback_truncates_answers_in_an_active_admission() {
        let original = vec![(key(0), Answered::Stated(0))];
        let mut solver = Solver {
            admission_answered: Some(original.clone()),
            ..Solver::default()
        };
        let outer = solver.mark();
        solver
            .admission_answered
            .as_mut()
            .unwrap()
            .push((key(1), Answered::Unmet));
        let inner = solver.mark();
        solver
            .admission_answered
            .as_mut()
            .unwrap()
            .push((key(2), Answered::Unmet));
        solver.restore(&inner);
        assert_eq!(solver.admission_answered.as_ref().unwrap().len(), 2);
        solver.restore(&outer);
        assert_eq!(solver.admission_answered, Some(original));
    }

    // GEN-16: a speculative false verdict cannot flip the committed true verdict.
    #[test]
    fn rollback_discards_false_verdicts_from_a_replay_probe() {
        let chain = vec![key(0), key(1)];
        let left_out = [(chain.clone(), Some(true))];
        let record = FlipRecord {
            key: key(1),
            site: site(),
            through_fields: false,
            depth: 2,
        };
        let committed = (vec![key(0)], Some(true));
        let mut solver = Solver {
            flip_run: Some(vec![committed.clone()]),
            ..Solver::default()
        };
        let probe = solver.mark();
        solver.flip_run.as_mut().unwrap().push((chain, Some(false)));
        assert!(record.flips(&left_out, solver.flip_run.as_ref().unwrap()));
        solver.restore(&probe);
        let verdicts = solver.flip_run.unwrap();
        assert_eq!(verdicts, [committed]);
        assert!(!record.flips(&left_out, &verdicts));
    }

    // GEN-16: only an admission's own test may name its candidate in a cycle note.
    #[test]
    fn candidate_attribution_requires_its_own_frame_and_rolls_back() {
        let mut solver = Solver {
            requirements_testing: vec![testing(0)],
            ..Solver::default()
        };
        let outer = solver.admission_frame();
        let first = solver.mark();
        solver.testing_candidate(outer, (0, 1));
        let overwrite = solver.mark();
        solver.testing_candidate(outer, (0, 2));
        solver.testing_candidate(None, (0, 3));
        assert_eq!(solver.requirements_testing[0].candidate, Some((0, 2)));

        solver.requirements_testing.push(testing(4));
        let inner = solver.admission_frame();
        solver.testing_candidate(outer, (0, 5));
        solver.testing_candidate(inner, (0, 6));
        assert_eq!(
            solver.requirements_testing.pop().unwrap().candidate,
            Some((0, 6))
        );
        assert_eq!(solver.requirements_testing[0].candidate, Some((0, 2)));
        solver.restore(&overwrite);
        assert_eq!(solver.requirements_testing[0].candidate, Some((0, 1)));
        solver.restore(&first);
        assert_eq!(solver.requirements_testing[0].candidate, None);
    }

    // GEN-16: only the same chain can reverse the verdict of a test on the way to a repeat.
    #[test]
    fn replay_compares_the_same_chain_from_the_repeats_depth() {
        let record = FlipRecord {
            key: key(1),
            site: site(),
            through_fields: false,
            depth: 2,
        };
        let chain = vec![key(0), key(1)];
        let left_out = [(chain.clone(), Some(true)), (vec![key(0)], Some(true))];
        let unrelated = [
            (vec![key(0), key(2)], Some(false)),
            (vec![key(0)], Some(false)),
        ];
        assert!(!record.flips(&left_out, &unrelated));
        assert!(!record.flips(&left_out, &[(chain.clone(), None)]));
        assert!(record.flips(&left_out, &[(chain, Some(false))]));
    }

    // GEN-13 and GEN-16: a discarded read restores the counters and repeat records
    // without replacing the root and records that the surrounding test owns.
    #[test]
    fn rollback_restores_shared_replay_observations() {
        let site = site();
        let (operator, _, _) = key(0);
        let root = Rc::new(SpecRoot {
            operator,
            file: site.file,
            operands: Vec::new(),
            result: None,
            site,
        });
        let flip = Rc::new(FlipRecord {
            key: key(1),
            site,
            through_fields: true,
            depth: 2,
        });
        let rejected = Rc::new(LeftOut {
            key: key(2),
            candidate: Some((0, 2)),
            steps: vec![key(2)],
        });
        let mut solver = Solver {
            progress: SolverProgress {
                past_requiring: 1,
                cycles: 2,
                spec_root: Some(root.clone()),
                flip_records: Rc::new(vec![flip.clone()]),
                left_out: Rc::new(vec![rejected.clone()]),
            },
            ..Solver::default()
        };
        let mark = solver.mark();
        Rc::make_mut(&mut solver.progress.flip_records).push(flip.clone());
        solver.clear_repeats();
        solver.progress.past_requiring += 1;
        solver.progress.cycles += 1;
        solver.restore(&mark);

        assert_eq!(solver.past_requiring(), 1);
        assert_eq!(solver.cycles(), 2);
        assert!(Rc::ptr_eq(
            solver.progress.spec_root.as_ref().unwrap(),
            &root
        ));
        assert!(Rc::ptr_eq(
            &solver.progress.flip_records,
            &mark.progress.flip_records
        ));
        assert!(Rc::ptr_eq(
            &solver.progress.left_out,
            &mark.progress.left_out
        ));
        assert_eq!(solver.progress.flip_records.len(), 1);
        assert_eq!(solver.progress.left_out.len(), 1);
    }
}
