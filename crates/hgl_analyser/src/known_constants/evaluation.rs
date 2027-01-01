//! Layer 5 execution of typed constants (UNIT-13). One root owns the
//! budget and lexical frames shared by its calls, defaults and statements.
//! Expression operations and written admission stay in the parent module.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;

use hgl_diagnostics::Location;

use super::{
    Declaration, ResolveDefaults, builtin_operation, callback_arguments, cmp_result_member_name,
    comparison_answer, comparison_call, is_core_length, key_value,
};
use crate::constant_values::ConstantSubstitution;
use crate::hir::{
    Answer, Argument, Body, Callee, Expectation, Expr, ExprKind, LocalId, Stmt, Value,
    selected_case,
};
use crate::instance_set::{Instance, whole_generics};
use crate::program_tables::ConstInputFault;
use crate::types::Parameter;
use crate::{
    Argument as GenericArgument, ConstantValue, Detail, Program, Role, Scalar, Signature, Type,
};

/// Match the size bound used for a growing generic value argument (GEN-13).
pub(crate) const INPUT_BUDGET: usize = 1 << 16;
/// The most expressions one inside another that a read follows.
pub(crate) const INPUT_DEPTH: usize = 64;

/// Parameters and locals of the running function. A declaration without an
/// initializer has a slot but no expression until assigned (CTRL-11).
pub(super) type Frame = Vec<(LocalId, Option<Rc<Expr>>)>;

/// FN-17: the functions that the parameters of one declaration hold, by slot.
/// `Rc` lets each lambda written there share them.
pub(super) type Functions = Rc<Vec<(LocalId, Supplied)>>;

/// A function given for a parameter.
#[derive(Clone)]
pub(super) struct Supplied {
    /// The [`ExprKind::StaticCallable`], which names no parameter itself.
    pub(super) function: Rc<Expr>,
    /// FN-14: what the function parameters named in a lambda's body are,
    /// which are those of the declaration it is written in.
    lexical: Functions,
}

impl Supplied {
    /// `function`, written where no function parameter can be named.
    fn closed(function: Rc<Expr>) -> Self {
        Self {
            function,
            lexical: Functions::default(),
        }
    }
}

/// One bounded read of a known value.
pub(crate) struct Reader<'a> {
    /// The program view in which this root was typed.
    pub(super) program: &'a Program,
    /// Known values in a reached expression or a bounded helper body.
    pub(super) locals: Option<&'a [(LocalId, Rc<Expr>)]>,
    /// The expressions this read may still visit.
    pub(crate) steps_left: usize,
    /// The bytes of text this read may still copy.
    pub(crate) text_left: usize,
    /// Active declaration and default reads for cycle detection.
    pub(super) reading: Vec<(Declaration, Option<usize>)>,
    /// The value functions a condition's read is running, the innermost
    /// last, each with the instance run where it is generic.
    running: Vec<(Declaration, Option<Arc<Instance>>)>,
    /// Completed proofs share this read's budget, never another read's.
    pub(super) proven_helpers: HashSet<Declaration>,
    /// Successful bounded helper reads, shared across lexical frames.
    pub(crate) helper_reads: usize,
    /// False where a call of a string helper stays unread.
    pub(crate) read_string_helpers: bool,
    /// CTRL-6: only a label follows configured implementations. For
    /// a label, remember whether we found one through its declarations.
    pub(super) label: Option<super::LabelRead>,
    /// Selected ordinary results in the HIR currently being walked (SVC-13).
    /// This read may keep collections with unread entries for projection.
    pub(super) composed: Option<&'a HashMap<*const Expr, Expr>>,
    /// FN-20: the parameters and locals of the value code being run, each
    /// with its value. Present during typed evaluation, including nested calls.
    pub(super) frame: Option<Frame>,
    /// The function parameters that the code being run can name. Apart from
    /// the frame, as a lambda numbers its own inputs from the first slot.
    pub(super) functions: Functions,
    /// What says of the calls such a read runs what only the call decides.
    pub(super) value_calls: Option<&'a dyn ValueCalls>,
    /// GEN-2d: resolve omitted generic arguments throughout this root.
    pub(super) defaults: Option<&'a ResolveDefaults<'a>>,
    /// Set where the read stopped at what has no value whoever evaluates it:
    /// a failure (ERR-9), or a literal the run's provider checks (LEX-12).
    /// Unset, it stopped at what this reader does not run.
    pub(super) no_value: bool,
}

/// What a call run while a condition is read has that its callee's
/// declaration alone does not say. The passes above this reader answer it.
pub(crate) trait ValueCalls {
    /// TYPE-1: whether a box's concrete payload type is stable as a key.
    fn stable_key(&self, ty: &Type) -> Option<bool>;
    /// TYPE-4: the field types of a concrete struct used in a key.
    fn key_fields(&self, ty: &Type) -> Option<Vec<Type>>;
    /// The instance `call` makes, where its callee is generic or read in a
    /// test's view and the call says all of its arguments (GEN-7, TST-1).
    /// During typing only the declared body is available.
    fn instance(&self, _call: &Expr) -> Option<Arc<Instance>> {
        None
    }
    /// What `callee` gives `parameter`, at `slot`, where the call leaves it
    /// out (UNIT-8): a default its operator owns, and one read for this
    /// call's generic arguments, among them.
    fn omitted(&self, callee: &Callee, slot: usize, parameter: &Parameter) -> Option<Expr>;
    /// What answers each requirement that `callee` states of every member of
    /// its type packs (GEN-10, GEN-16), which its own answers leave out.
    fn member_answers(&self, _callee: &Callee) -> Option<Vec<Answer>> {
        None
    }
}

/// What evaluating an expression where the call is compiled comes to.
pub(crate) enum Evaluated<T> {
    /// Its value.
    Value(T),
    /// It has none there: it reads what is no constant, it fails (ERR-9), or
    /// a provider is asked (NATIVE-7, LEX-12).
    None,
    /// The read exhausted its steps or recursive depth (UNIT-13).
    ReaderLimit,
    /// An operation or value outside the reader's support.
    Unsupported,
}

impl<'a> Reader<'a> {
    /// Start a root with fresh step and text budgets.
    pub(crate) fn new(program: &'a Program) -> Self {
        Self {
            program,
            locals: None,
            steps_left: INPUT_BUDGET,
            text_left: INPUT_BUDGET,
            reading: Vec::new(),
            running: Vec::new(),
            functions: Functions::default(),
            proven_helpers: HashSet::new(),
            helper_reads: 0,
            read_string_helpers: true,
            label: None,
            composed: None,
            frame: None,
            value_calls: None,
            defaults: None,
            no_value: false,
        }
    }

    /// FN-20, FN-19a.3: project the evaluated condition onto a boolean.
    pub(crate) fn condition_value(
        self,
        calls: &'a dyn ValueCalls,
        condition: &Expr,
        generics: &[(Location, &GenericArgument)],
        values: Vec<(LocalId, Rc<Expr>)>,
    ) -> Evaluated<bool> {
        match self.evaluate(calls, condition, generics, values) {
            Evaluated::Value(Expr {
                kind: ExprKind::Literal(Value::Bool(value)),
                ..
            }) => Evaluated::Value(value),
            Evaluated::None => Evaluated::None,
            Evaluated::ReaderLimit => Evaluated::ReaderLimit,
            Evaluated::Value(_) | Evaluated::Unsupported => Evaluated::Unsupported,
        }
    }

    /// OPS-12: evaluate a selected compare_ and preserve an ERR-9 failure.
    pub(crate) fn constant_outcome(
        mut self,
        calls: &'a dyn ValueCalls,
        comparison: &Expr,
    ) -> Evaluated<&'a str> {
        self.frame = Some(Vec::new());
        self.value_calls = Some(calls);
        match self.comparison_outcome(comparison, INPUT_DEPTH, &[]) {
            Ok(member) => Evaluated::Value(member),
            Err(ConstInputFault::ReaderLimit) => Evaluated::ReaderLimit,
            Err(ConstInputFault::Unread) if self.no_value => Evaluated::None,
            Err(ConstInputFault::Unread | ConstInputFault::TextLimit) => Evaluated::Unsupported,
        }
    }

    /// UNIT-13: run one admitted typed expression. Consuming the reader
    /// keeps frame bindings and exhaustion local to this root.
    pub(super) fn evaluate(
        mut self,
        calls: &'a dyn ValueCalls,
        expression: &Expr,
        generics: &[(Location, &GenericArgument)],
        values: Vec<(LocalId, Rc<Expr>)>,
    ) -> Evaluated<Expr> {
        self.read_string_helpers = false;
        // What a call gives as a constant names no parameter of its caller.
        let functions = values
            .iter()
            .filter(|(_, value)| matches!(value.kind, ExprKind::StaticCallable(_)))
            .map(|(slot, value)| {
                let supplied = Supplied::closed(Rc::clone(value));
                (*slot, supplied)
            });
        self.functions = Rc::new(functions.collect());
        self.frame = Some(
            values
                .into_iter()
                .map(|(id, value)| (id, Some(value)))
                .collect(),
        );
        self.value_calls = Some(calls);
        match self.read(expression, INPUT_DEPTH, generics) {
            Ok(value) => Evaluated::Value(value),
            Err(ConstInputFault::ReaderLimit) => Evaluated::ReaderLimit,
            Err(ConstInputFault::Unread) if self.no_value => Evaluated::None,
            Err(ConstInputFault::Unread | ConstInputFault::TextLimit) => Evaluated::Unsupported,
        }
    }

    /// Borrow one lexical frame without resetting the shared reader budgets.
    pub(super) fn in_local_scope(
        &mut self,
        expression: &Expr,
        depth: usize,
        locals: &[(LocalId, Rc<Expr>)],
    ) -> Result<Expr, ConstInputFault> {
        let mut scope = Reader {
            locals: Some(locals),
            steps_left: self.steps_left,
            text_left: self.text_left,
            reading: self.reading.clone(),
            proven_helpers: self.proven_helpers.clone(),
            helper_reads: self.helper_reads,
            read_string_helpers: self.read_string_helpers,
            label: self.label,
            ..Reader::new(self.program)
        };
        let read = scope.read(expression, depth, &[]);
        self.steps_left = scope.steps_left;
        self.text_left = scope.text_left;
        self.proven_helpers = scope.proven_helpers;
        self.helper_reads = scope.helper_reads;
        read
    }

    /// The function that the parameter at `slot` holds, where the code being
    /// run can name it.
    pub(super) fn supplied(&self, slot: LocalId) -> Option<Supplied> {
        let (_, supplied) = self.functions.iter().find(|(id, _)| *id == slot)?;
        Some(supplied.clone())
    }

    /// Binds `local` in the frame being run, in place of what it held.
    fn bind(&mut self, local: LocalId, value: Option<Expr>) {
        let value = value.map(Rc::new);
        let Some(frame) = &mut self.frame else { return };
        match frame.iter_mut().find(|(id, _)| *id == local) {
            Some((_, held)) => *held = value,
            None => frame.push((local, value)),
        }
    }

    /// UNIT-13, FN-20: what a call of a value function or of an operator
    /// gives: core's own operation, or the body of one written in HGL, run
    /// with its arguments. Any other, a native one among them, is unread.
    pub(super) fn call_value(
        &mut self,
        expression: &Expr,
        depth: usize,
        generics: &[(Location, &GenericArgument)],
    ) -> Result<Expr, ConstInputFault> {
        use ConstInputFault::Unread;

        // OPS-3: `a <=> b` is itself a value, which a body can return. This
        // goes before the builtin operations, which give literals alone: the
        // `<=>` of two scalars is one of them, and gives an enum member.
        if let Some(member) = self.core_outcome(expression, depth, generics)? {
            return outcome_member(self.program, expression, member).ok_or(Unread);
        }
        if builtin_operation(self.program, expression) {
            return self.operation(expression, depth, generics);
        }
        // GEN-2d: instance lookup and the frame's generic bindings must
        // see the same call. Copy only a call whose arguments changed.
        let mut resolved;
        let expression = if let Some(resolve) = self.defaults
            && let ExprKind::Call { callee, .. } = &expression.kind
            && let Some(arguments) = resolve(callee)
        {
            resolved = expression.clone();
            let ExprKind::Call {
                callee: Callee::Function { generics, .. } | Callee::Candidate { generics, .. },
                ..
            } = &mut resolved.kind
            else {
                return Err(Unread);
            };
            *generics = arguments;
            &resolved
        } else {
            expression
        };
        self.resolved_call_value(expression, depth, generics)
    }

    /// FN-14, FN-17: run a closed lambda with its own frame and lexical functions.
    fn lambda_value(
        &mut self,
        body: &Body,
        frame: Frame,
        functions: Functions,
        depth: usize,
        generics: &[(Location, &GenericArgument)],
    ) -> Result<Expr, ConstInputFault> {
        let caller = self.frame.replace(frame);
        let outer = std::mem::replace(&mut self.functions, functions);
        let result = self.body_value(&[], body, depth, generics);
        self.functions = outer;
        self.frame = caller;
        result
    }

    /// FN-17, FN-20: evaluate a non-builtin call with its GEN-2d defaults in place.
    fn resolved_call_value(
        &mut self,
        expression: &Expr,
        depth: usize,
        generics: &[(Location, &GenericArgument)],
    ) -> Result<Expr, ConstInputFault> {
        use ConstInputFault::Unread;

        let ExprKind::Call {
            callee, arguments, ..
        } = &expression.kind
        else {
            return Err(Unread);
        };
        if let Some((operator, comparison)) = comparison_answer(self.program, expression) {
            let member = self.comparison_outcome(&comparison, depth, generics)?;
            let value = super::comparison_truth(operator, member).ok_or(Unread)?;
            return Ok(Expr {
                kind: ExprKind::Literal(Value::Bool(value)),
                ..expression.clone()
            });
        }
        // FN-14, FN-19a.3: a direct anonymous call in a constant
        // guard can close over constants already substituted by the typer.
        if let Callee::Anonymous(function) = callee
            && function.captures.is_empty()
        {
            let (frame, functions) = self.argument_values(arguments, depth, generics)?;
            return self.lambda_value(&function.body, frame, Rc::new(functions), depth, generics);
        }
        // FN-17, FN-20: evaluate the outer condition with the function
        // given, keeping the arguments written at the parameter call.
        let supplied;
        let placed_arguments;
        let (reference, callee, arguments) = if let Callee::Parameter { parameter, .. } = callee {
            supplied = self.supplied(*parameter).ok_or(Unread)?;
            let ExprKind::StaticCallable(target) = &supplied.function.kind else {
                return Err(Unread);
            };
            // FN-14: a closed lambda numbers its own inputs first, and
            // names the function parameters of where it is written.
            if let Callee::Anonymous(function) = target.as_ref() {
                if !function.captures.is_empty() {
                    return Err(Unread);
                }
                let (frame, _) = self.argument_values(arguments, depth, generics)?;
                let lexical = Rc::clone(&supplied.lexical);
                return self.lambda_value(&function.body, frame, lexical, depth, &[]);
            }
            placed_arguments = callback_arguments(self.program, target, arguments);
            (
                supplied.function.as_ref(),
                target.as_ref(),
                placed_arguments.as_ref(),
            )
        } else {
            (expression, callee, arguments.as_slice())
        };
        let (module, declaration) = callee.declaration().ok_or(Unread)?;
        let id = (module, declaration);
        let program = self.program;
        let unit = &program.modules[module];
        if is_core_length(program, callee) {
            return self.length(expression, arguments, depth, generics);
        }
        let Some(Detail::Callable(signature)) = unit.details.get(declaration) else {
            return Err(Unread);
        };
        if !matches!(
            unit.declarations[declaration].kind,
            crate::DeclarationKind::Function(Role::Value)
                | crate::DeclarationKind::Implementation(Role::Value, _)
        ) || signature
            .parameters
            .iter()
            .any(|parameter| parameter.var || parameter.reference || parameter.pack.is_some())
        {
            return Err(Unread);
        }
        // GEN-7: a generic function is run as its instance has it. Where the
        // call leaves an argument open, the declaration's own reading serves
        // but for what each instance selects.
        let instance = self
            .value_calls
            .filter(|_| whole_generics(program, callee))
            .and_then(|calls| calls.instance(reference));
        // UNIT-13: a recursion runs until it ends or the read's depth or
        // steps do. GEN-13: one that asks for another instance of itself
        // may never stop making them, and is not followed.
        let key = instance.as_deref().map(Instance::key);
        let another = |(running, made): &(Declaration, Option<Arc<Instance>>)| {
            *running == id && made.as_deref().map(Instance::key) != key
        };
        if self.running.iter().any(another) {
            return Err(Unread);
        }
        let none: &[Expectation] = &[];
        let stated = unit.expectations.get(declaration);
        let stated = stated.map_or(none, |stated| &stated.lines);
        let (body, lines, parameters) = match &instance {
            Some(instance) => {
                let lines = match instance.expectations() {
                    Some(lines) => &lines.lines[..],
                    None if stated.is_empty() => none,
                    None => return Err(Unread),
                };
                (instance.body(), lines, &instance.signature().parameters)
            }
            None => {
                let selects = [&unit.selecting, &unit.expect_selecting]
                    .into_iter()
                    .filter_map(|selecting| selecting.get(declaration))
                    .any(|calls| !calls.is_empty());
                let body = unit.bodies.get(declaration).and_then(Option::as_ref);
                match body {
                    Some(body) if !selects => (body, stated, &signature.parameters),
                    _ => return Err(Unread),
                }
            }
        };
        let placed = placed_generics(signature, callee, generics);
        let own: Vec<_> = placed.iter().map(|(at, given)| (*at, given)).collect();
        let (mut frame, mut functions) = self.argument_values(arguments, depth, generics)?;
        for (slot, parameter) in parameters.iter().enumerate() {
            if slot < signature.parameters.len() && !frame.iter().any(|(given, _)| *given == slot) {
                let default = self
                    .value_calls
                    .and_then(|calls| calls.omitted(callee, slot, parameter))
                    .ok_or(Unread)?;
                let value = self.read_declaration(id, Some(slot), &default, depth, &own)?;
                let value = Rc::new(value);
                if matches!(value.kind, ExprKind::StaticCallable(_)) {
                    functions.push((slot, Supplied::closed(Rc::clone(&value))));
                }
                frame.push((slot, Some(value)));
            }
        }
        let caller = self.frame.replace(frame);
        let outer = std::mem::replace(&mut self.functions, Rc::new(functions));
        self.running.push((id, instance.clone()));
        let result = self.body_value(lines, body, depth, &own);
        self.running.pop();
        self.functions = outer;
        self.frame = caller;
        result
    }

    /// OPS-12: the outcome of a selected `compare_`: core's own, or what the
    /// body of one written in HGL gives.
    fn comparison_outcome(
        &mut self,
        comparison: &Expr,
        depth: usize,
        generics: &[(Location, &GenericArgument)],
    ) -> Result<&'a str, ConstInputFault> {
        use ConstInputFault::Unread;
        if let Some(member) = self.core_outcome(comparison, depth, generics)? {
            return Ok(member);
        }
        let depth = depth.checked_sub(1).ok_or(ConstInputFault::ReaderLimit)?;
        let core = self.program.core().ok_or(Unread)?;
        let outcome = self.call_value(comparison, depth, generics)?;
        cmp_result_member_name(self.program, core, &outcome).ok_or(Unread)
    }

    /// OPS-14: evaluate Core's list and tuple outcomes using the
    /// comparison answers selected for their positions, and that of two
    /// scalars, which is native. `None` for any other call: it is no
    /// `compare_` of Core, or one with a body to run.
    fn core_outcome(
        &mut self,
        comparison: &Expr,
        depth: usize,
        generics: &[(Location, &GenericArgument)],
    ) -> Result<Option<&'a str>, ConstInputFault> {
        use ConstInputFault::Unread;
        let program = self.program;
        let Some(core) = program.core() else {
            return Ok(None);
        };
        // Every call is asked this, `+` of two lists among them.
        let ExprKind::Call {
            callee: Callee::Candidate { operator, .. },
            ..
        } = &comparison.kind
        else {
            return Ok(None);
        };
        if operator.0 != core || program.modules[core].declarations[operator.1].name != "compare_" {
            return Ok(None);
        }
        let depth = depth.checked_sub(1).ok_or(ConstInputFault::ReaderLimit)?;
        if let ExprKind::Call {
            callee:
                callee @ Callee::Candidate {
                    module,
                    declaration,
                    requirements,
                    test_candidates,
                    ..
                },
            arguments,
            ..
        } = &comparison.kind
            && *module == core
            && let Detail::Callable(signature) = &program.modules[core].details[*declaration]
            && let [lhs, rhs] = signature.parameters.as_slice()
            && let [left, right] = arguments.as_slice()
            && matches!(
                (&lhs.ty, &rhs.ty),
                (Type::List { .. }, Type::List { .. }) | (Type::Tuple(_), Type::Tuple(_))
            )
        {
            let swapped = given_in_reverse(left, right)?;
            let first = self.read(&left.value, depth, generics)?;
            let second = self.read(&right.value, depth, generics)?;
            let (left, right) = in_slots(swapped, first, second);
            // GEN-16: one that answers a requirement has the answers for its
            // positions with it; a call of it, as `compare_(a, b)`, has none.
            let members;
            let requirements = if requirements.is_empty() && matches!(lhs.ty, Type::Tuple(_)) {
                let answers = self
                    .value_calls
                    .and_then(|calls| calls.member_answers(callee));
                members = answers.unwrap_or_default();
                members.as_slice()
            } else {
                requirements.as_slice()
            };
            let (left, right, answers) = match (left.kind, right.kind) {
                (ExprKind::Sequence(left), ExprKind::Sequence(right)) => {
                    match left.len().cmp(&right.len()) {
                        std::cmp::Ordering::Less => return Ok(Some("less")),
                        std::cmp::Ordering::Greater => return Ok(Some("greater")),
                        std::cmp::Ordering::Equal => {}
                    }
                    let [part] = requirements else {
                        return Err(Unread);
                    };
                    let answers = vec![part; left.len()];
                    (left, right, answers)
                }
                (ExprKind::Tuple(left), ExprKind::Tuple(right)) if left.len() == right.len() => {
                    let [pack] = callee.type_packs() else {
                        return Err(Unread);
                    };
                    let answers = position_answers(&pack.types, requirements).ok_or(Unread)?;
                    if answers.len() != left.len() {
                        return Err(Unread);
                    }
                    (left, right, answers)
                }
                _ => return Err(Unread),
            };
            for ((left, right), answer) in left.into_iter().zip(right).zip(answers) {
                self.step()?;
                let part = comparison_call(
                    program,
                    answer,
                    [left, right],
                    (*test_candidates, comparison.at),
                )
                .ok_or(Unread)?;
                let outcome = self.comparison_outcome(&part, depth, generics)?;
                if outcome != "equivalent" {
                    return Ok(Some(outcome));
                }
            }
            return Ok(Some("equivalent"));
        }
        // OPS-2, NUM-6: a native scalar leaf has no HGL body. Use the
        // same exact scalar ordering as the Boolean comparison shortcut.
        if let ExprKind::Call {
            callee:
                Callee::Candidate {
                    module,
                    declaration,
                    requirements,
                    ..
                },
            arguments,
            ..
        } = &comparison.kind
            && *module == core
            && requirements.is_empty()
            && matches!(
                program.modules[core].declarations[*declaration].kind,
                crate::DeclarationKind::NativeCandidate(Role::Value, Some(operator))
                    if operator.module == core
                        && program.modules[core].declarations[operator.declaration].name == "compare_"
            )
            && let [left, right] = arguments.as_slice()
        {
            let swapped = given_in_reverse(left, right)?;
            let first = self.scalar(&left.value, depth, generics)?;
            let second = self.scalar(&right.value, depth, generics)?;
            let (left, right) = in_slots(swapped, first, second);
            let number = |value: &ConstantValue| {
                matches!(value, ConstantValue::Int(_) | ConstantValue::Float(_))
            };
            let nan = |value: &ConstantValue| matches!(value, ConstantValue::Float(value) if value.is_nan());
            if number(&left) && number(&right) && (nan(&left) || nan(&right)) {
                return Ok(Some("unordered"));
            }
            return match crate::constant_values::ordered(&left, &right).ok_or(Unread)? {
                std::cmp::Ordering::Less => Ok(Some("less")),
                std::cmp::Ordering::Equal => Ok(Some("equivalent")),
                std::cmp::Ordering::Greater => Ok(Some("greater")),
            };
        }
        Ok(None)
    }

    /// FN-17: named and anonymous functions read arguments in the caller.
    /// The functions among them are given apart too: a lambda with those the
    /// caller can name, and one that the caller only hands on as it got it.
    fn argument_values(
        &mut self,
        arguments: &[Argument],
        depth: usize,
        generics: &[(Location, &GenericArgument)],
    ) -> Result<(Frame, Vec<(LocalId, Supplied)>), ConstInputFault> {
        // EXPR-2: "in the order written", which a block that assigns can
        // tell from the order of the parameters.
        let mut frame = Vec::with_capacity(arguments.len());
        let mut functions = Vec::new();
        for argument in arguments {
            let slot = argument.parameter.ok_or(ConstInputFault::Unread)?;
            let value = Rc::new(self.read(&argument.value, depth, generics)?);
            if let ExprKind::StaticCallable(given) = &argument.value.kind {
                let supplied = match given.as_ref() {
                    Callee::Parameter { parameter, .. } => {
                        self.supplied(*parameter).ok_or(ConstInputFault::Unread)?
                    }
                    _ => Supplied {
                        function: Rc::clone(&value),
                        lexical: Rc::clone(&self.functions),
                    },
                };
                functions.push((slot, supplied));
            }
            frame.push((slot, Some(value)));
        }
        Ok((frame, functions))
    }

    /// The result of a value function's `body`, its frame in place. Its own
    /// `expect` `lines` are checked before it (FN-20): the call fails where
    /// one is false.
    fn body_value(
        &mut self,
        lines: &[Expectation],
        body: &Body,
        depth: usize,
        generics: &[(Location, &GenericArgument)],
    ) -> Result<Expr, ConstInputFault> {
        for line in lines {
            // A condition numbers its own locals from the parameters on, as
            // the body does: they are taken back after it.
            let parameters = self.frame.clone();
            let holds = self.scalar(&line.condition, depth, generics);
            self.frame = parameters;
            match holds? {
                ConstantValue::Bool(true) => {}
                ConstantValue::Bool(false) => return Err(self.fails()),
                _ => return Err(ConstInputFault::Unread),
            }
        }
        self.run(&body.statements, depth, generics)?
            .ok_or(ConstInputFault::Unread)
    }

    /// Runs the statements of value code in the frame (UNIT-13): what a
    /// `return` among them gives, or `None` where they run to their end.
    /// Every pass and statement spends a step, which bounds a loop.
    pub(super) fn run(
        &mut self,
        statements: &[Stmt],
        depth: usize,
        generics: &[(Location, &GenericArgument)],
    ) -> Result<Option<Expr>, ConstInputFault> {
        use ConstInputFault::{ReaderLimit, Unread};

        let next = depth.checked_sub(1).ok_or(ReaderLimit)?;
        for statement in statements {
            self.step()?;
            let returned = match statement {
                // CTRL-11: reset the slot on every entry, including in loops.
                Stmt::Declare { local, value: None } => {
                    self.bind(*local, None);
                    None
                }
                Stmt::Declare {
                    local,
                    value: Some(value),
                }
                // A compound assignment's value holds its operator.
                | Stmt::Assign { local, value, .. } => {
                    let value = self.read(value, next, generics)?;
                    self.bind(*local, Some(value));
                    None
                }
                Stmt::Return {
                    value: Some(value), ..
                } => Some(self.read(value, next, generics)?),
                Stmt::Expr(value) => self.run_expression(value, next, generics)?,
                Stmt::For {
                    names,
                    sequence,
                    body,
                    ..
                } => self.run_for(names, sequence, body, next, generics)?,
                Stmt::While {
                    condition: Some(condition),
                    body,
                    ..
                } => {
                    let mut returned = None;
                    while returned.is_none() {
                        self.step()?;
                        match self.scalar(condition, next, generics)? {
                            ConstantValue::Bool(true) => {
                                returned = self.run(body, next, generics)?;
                            }
                            ConstantValue::Bool(false) => break,
                            _ => return Err(Unread),
                        }
                    }
                    returned
                }
                Stmt::Switch {
                    selector,
                    cases,
                    default,
                    ..
                } => {
                    let selector = self.read(selector, next, generics)?;
                    let selected = selected_case(&selector, cases).ok_or(Unread)?;
                    let body = selected.map(|position| &cases[position].body);
                    match body.or(default.as_ref()) {
                        Some(body) => self.run(body, next, generics)?,
                        // CTRL-6: `switch.unmatched`.
                        None => return Err(self.fails()),
                    }
                }
                _ => return Err(Unread),
            };
            if returned.is_some() {
                return Ok(returned);
            }
        }
        Ok(None)
    }

    /// Spends one step of the read's budget.
    pub(super) fn step(&mut self) -> Result<(), ConstInputFault> {
        self.steps_left = self
            .steps_left
            .checked_sub(1)
            .ok_or(ConstInputFault::ReaderLimit)?;
        Ok(())
    }

    /// An expression run as a statement: an `if` or a block may `return`.
    /// Any other is evaluated for its failure alone.
    fn run_expression(
        &mut self,
        expression: &Expr,
        depth: usize,
        generics: &[(Location, &GenericArgument)],
    ) -> Result<Option<Expr>, ConstInputFault> {
        use ConstInputFault::{ReaderLimit, Unread};

        let next = depth.checked_sub(1).ok_or(ReaderLimit)?;
        self.step()?;
        match &expression.kind {
            ExprKind::If {
                condition,
                then,
                otherwise,
                ..
            } => match (self.scalar(condition, next, generics)?, otherwise) {
                (ConstantValue::Bool(true), _) => self.run_expression(then, next, generics),
                (ConstantValue::Bool(false), Some(branch)) => {
                    self.run_expression(branch, next, generics)
                }
                (ConstantValue::Bool(false), None) => Ok(None),
                _ => Err(Unread),
            },
            ExprKind::Block {
                statements, value, ..
            } => match (self.run(statements, next, generics)?, value) {
                (None, Some(value)) => self.run_expression(value, next, generics),
                (returned, _) => Ok(returned),
            },
            _ => self.read(expression, next, generics).map(|_| None),
        }
    }

    /// CTRL-12, CTRL-17, EXPR-16: read the iterable once before the body
    /// can rebind it. A dictionary supplies both locals on every pass.
    fn run_for(
        &mut self,
        names: &[LocalId],
        sequence: &Expr,
        body: &[Stmt],
        depth: usize,
        generics: &[(Location, &GenericArgument)],
    ) -> Result<Option<Expr>, ConstInputFault> {
        use ConstInputFault::Unread;

        if let ExprKind::Range { lower, upper } = &sequence.kind {
            let &[name] = names else {
                return Err(Unread);
            };
            let (ConstantValue::Int(from), ConstantValue::Int(to)) = (
                self.scalar(lower, depth, generics)?,
                self.scalar(upper, depth, generics)?,
            ) else {
                return Err(Unread);
            };
            for position in from..to {
                self.step()?;
                let value = Expr::unsettled(
                    ExprKind::Literal(Value::Int(position)),
                    Type::Scalar(Scalar::I64),
                    sequence.at,
                );
                self.bind(name, Some(value));
                if let Some(returned) = self.run(body, depth, generics)? {
                    return Ok(Some(returned));
                }
            }
            return Ok(None);
        }
        let read = self.read(sequence, depth, generics)?;
        match (names, collection_entries(read)?) {
            (&[name], ExprKind::Sequence(entries)) => {
                for entry in entries {
                    self.step()?;
                    self.bind(name, Some(entry));
                    if let Some(returned) = self.run(body, depth, generics)? {
                        return Ok(Some(returned));
                    }
                }
            }
            (&[key, value], ExprKind::Pairs(entries)) => {
                for (k, v) in entries {
                    self.step()?;
                    self.bind(key, Some(k));
                    self.bind(value, Some(v));
                    if let Some(returned) = self.run(body, depth, generics)? {
                        return Ok(Some(returned));
                    }
                }
            }
            _ => return Err(Unread),
        }
        Ok(None)
    }

    /// COLL-1: count the entries a loop would visit, or characters of a string.
    fn length(
        &mut self,
        expression: &Expr,
        arguments: &[Argument],
        depth: usize,
        generics: &[(Location, &GenericArgument)],
    ) -> Result<Expr, ConstInputFault> {
        use ConstInputFault::Unread;

        let [argument] = arguments else {
            return Err(Unread);
        };
        let read = self.read(&argument.value, depth, generics)?;
        let count = if let ExprKind::Literal(Value::Str(text)) = &read.kind {
            text.chars().count()
        } else {
            match collection_entries(read)? {
                ExprKind::Sequence(entries) => entries.len(),
                ExprKind::Pairs(entries) => entries.len(),
                _ => return Err(Unread),
            }
        };
        let count = i64::try_from(count).map_err(|_| Unread)?;
        Ok(Expr::unsettled(
            ExprKind::Literal(Value::Int(count)),
            expression.ty.clone(),
            expression.at,
        ))
    }
}

/// EXPR-9, CTRL-12: evaluate every entry before merging keys that coincide
/// only at the call. A set or dictionary promises no iteration order.
fn collection_entries(read: Expr) -> Result<ExprKind, ConstInputFault> {
    use ConstInputFault::Unread;

    match (read.kind, &read.ty) {
        (sequence @ ExprKind::Sequence(_), Type::List { .. }) => Ok(sequence),
        (ExprKind::Sequence(entries), Type::Set(_)) => {
            let mut held = BTreeMap::new();
            for entry in entries {
                let mut key = String::new();
                key_value(&entry, &mut key)?;
                held.entry(key).or_insert(entry);
            }
            Ok(ExprKind::Sequence(held.into_values().collect()))
        }
        (ExprKind::Pairs(entries), Type::Dict { .. }) => {
            let mut held = BTreeMap::new();
            for (key, value) in entries {
                let mut text = String::new();
                key_value(&key, &mut text)?;
                held.insert(text, (key, value));
            }
            Ok(ExprKind::Pairs(held.into_values().collect()))
        }
        _ => Err(Unread),
    }
}

/// GEN-13: the generic arguments that a call of `callee` gives, each with its
/// parameter's place and with the caller's own values, `generics`, in it.
fn placed_generics(
    signature: &Signature,
    callee: &Callee,
    generics: &[(Location, &GenericArgument)],
) -> Vec<(Location, GenericArgument)> {
    let given = |at: Location| {
        generics.iter().find_map(|(own, argument)| match argument {
            GenericArgument::Constant(constant) if *own == at => Some(constant.value.clone()),
            _ => None,
        })
    };
    signature
        .generics
        .iter()
        .map(|generic| generic.at)
        .zip(callee.generics().iter().map(|argument| match argument {
            GenericArgument::Constant(constant) => {
                GenericArgument::Constant(crate::types::Constant {
                    text: constant.text.clone(),
                    value: constant.value.substituted(&given),
                })
            }
            other => other.clone(),
        }))
        .collect()
}

#[cfg(test)]
impl<'a> Reader<'a> {
    /// The pre-extraction FN-20 argument setup for comparison in tests.
    pub(crate) fn direct_argument(
        mut self,
        calls: &'a dyn ValueCalls,
        argument: &Expr,
    ) -> Result<Expr, ConstInputFault> {
        self.read_string_helpers = false;
        self.frame = Some(Vec::new());
        self.value_calls = Some(calls);
        self.read(argument, INPUT_DEPTH, &[])
    }
}

/// EXPR-2, FN-8: whether the two arguments of a `compare_` of Core, in the
/// order written, give `rhs` before `lhs`, as `compare_(rhs: a, lhs: b)` does.
fn given_in_reverse(first: &Argument, second: &Argument) -> Result<bool, ConstInputFault> {
    match (first.parameter, second.parameter) {
        (Some(0), Some(1)) => Ok(false),
        (Some(1), Some(0)) => Ok(true),
        _ => Err(ConstInputFault::Unread),
    }
}

/// The values of two arguments, read in the order written, as `lhs` and `rhs`.
fn in_slots<T>(swapped: bool, first: T, second: T) -> (T, T) {
    if swapped {
        (second, first)
    } else {
        (first, second)
    }
}

/// GEN-10: the answer for each position of a tuple of `types`, from `answers`,
/// which has one for each different type among them, in the order first met.
/// `None` where a type has no answer.
fn position_answers<'e>(types: &[Type], answers: &'e [Answer]) -> Option<Vec<&'e Answer>> {
    let mut different: Vec<&Type> = Vec::new();
    for ty in types {
        if !different.contains(&ty) {
            different.push(ty);
        }
    }
    if different.len() != answers.len() {
        return None;
    }
    types
        .iter()
        .map(|ty| {
            let index = different.iter().position(|other| *other == ty)?;
            answers.get(index)
        })
        .collect()
}

/// The member `name` of core's `CmpResult`, as the value of `comparison`, a
/// call that gives one (OPS-3).
fn outcome_member(program: &Program, comparison: &Expr, name: &str) -> Option<Expr> {
    let Type::Named {
        module,
        declaration,
        ..
    } = &comparison.ty
    else {
        return None;
    };
    let Detail::Enum(read) = program.modules[*module].details.get(*declaration)? else {
        return None;
    };
    let member = read.members.iter().position(|member| member.name == name)?;
    Some(Expr {
        kind: ExprKind::EnumMember {
            module: *module,
            declaration: *declaration,
            member,
        },
        ..comparison.clone()
    })
}
