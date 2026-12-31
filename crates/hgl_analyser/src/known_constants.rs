//! Read the value of an expression that is known at compile time (UNIT-13,
//! FN-1), within a bounded budget (layer 5): literals, module constants,
//! the parts of a composite value, builtin operations, simple string
//! helpers and configured labels. `const_inputs`, the pattern reader and
//! the typer ask it.

use crate::constant::{ConstantLiterals, ConstantSubstitution};
use easy_ext::ext;
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;

use hgl_diagnostics::Location;

use crate::body::OwnerId;
use crate::hir::{
    Answer, Argument, BinaryOperator, Body, Callee, Expectation, Expr, ExprKind, Form, LocalId,
    Stmt, UnaryOperator, Value, ValueCategory, selected_case,
};
use crate::instance_set::Instance;
use crate::program_tables::ConstInputFault;
use crate::types::Parameter;
use crate::{
    Argument as GenericArgument, Binding, ConstantValue, Detail, Program, Role, Scalar, Signature,
    Type,
};

/// A declaration: its module and its place there.
pub(crate) type Declaration = (usize, usize);

/// Match the size bound used for a growing generic value argument (GEN-13).
pub(crate) const INPUT_BUDGET: usize = 1 << 16;
/// The most expressions one inside another that a read follows.
pub(crate) const INPUT_DEPTH: usize = 64;

/// Read a string for a source check when the expression's owner is known.
pub(crate) fn known_store_key_in(
    program: &Program,
    owner: Option<OwnerId>,
    expression: &Expr,
) -> Option<String> {
    if program.is_runtime_store_key_in(owner, expression.at)
        && !program.proven_store_input(expression)
    {
        return None;
    }
    if let ExprKind::Literal(Value::Str(text)) = &expression.kind {
        return Some(text.clone());
    }
    let mut reader = Reader::new(program);
    reader.read_string_helpers = false;
    let read = reader.read(expression, INPUT_DEPTH, &[]).ok()?;
    match read.kind {
        ExprKind::Literal(Value::Str(text)) => Some(text),
        _ => None,
    }
}

/// Bindings whose value is known.
#[ext(KnownBindings)]
impl Program {
    /// Every parameter this reified expression reads is fixed on this route.
    pub(crate) fn proven_store_input(&self, value: &Expr) -> bool {
        let contexts = self.store_input_contexts.borrow();
        let Some(context) = contexts.last().filter(|context| !context.fixed.is_empty()) else {
            return false;
        };
        let mut found = false;
        let mut fixed = true;
        value.walk(&mut |part| {
            if let Some(parameter) = self.store_binding(part.at)
                && context.parameters.contains(parameter)
            {
                found = true;
                fixed &= context.fixed.contains(parameter);
            }
        });
        found && fixed
    }

    /// TIME-12: HIR crossing the public boundary carries locations only.
    /// Recover the occurrence from the owner's site index before lookup.
    pub(crate) fn store_binding(&self, at: Location) -> Option<&Location> {
        let store = &self.body_tree;
        store.owners.iter().find_map(|body| self.local_at(body, at))
    }

    /// Equal-span wrappers can have no use. The index of a containing
    /// test can also return a site in one of its helper declarations.
    pub(crate) fn local_at(
        &self,
        body: &crate::body::OwnerBody,
        at: Location,
    ) -> Option<&Location> {
        let store = &self.body_tree;
        if store.files[body.key.file as usize].file != at.file {
            return None;
        }
        body.sites.all_at(at.span).find_map(|site| {
            let used = store.owner(site.owner).use_at(site.origin)?;
            match self.binding_of(site.owner, used)? {
                Binding::Local { at, .. } => Some(at),
                _ => None,
            }
        })
    }
}

/// Parameters and locals of the running function. A declaration without an
/// initializer has a slot but no expression until assigned (CTRL-11).
type Frame = Vec<(LocalId, Option<Rc<Expr>>)>;

/// FN-17: the functions that the parameters of one declaration hold, by slot.
/// `Rc` lets each lambda written there share them.
type Functions = Rc<Vec<(LocalId, Supplied)>>;

/// A function given for a parameter.
#[derive(Clone)]
struct Supplied {
    /// The [`ExprKind::StaticCallable`], which names no parameter itself.
    function: Rc<Expr>,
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

/// GEN-2d: the enclosing pass supplies a call's omitted generic arguments
/// on demand, including in a helper body reached during evaluation.
pub(crate) type ResolveDefaults<'a> = dyn Fn(&Callee) -> Option<Vec<GenericArgument>> + 'a;

/// One bounded read of a known value.
pub(crate) struct Reader<'a> {
    program: &'a Program,
    /// Known values in a reached expression or a bounded helper body.
    locals: Option<&'a [(LocalId, Rc<Expr>)]>,
    /// The expressions this read may still visit.
    pub(crate) steps_left: usize,
    /// The bytes of text this read may still copy.
    pub(crate) text_left: usize,
    reading: Vec<(Declaration, Option<usize>)>,
    /// The value functions a condition's read is running, the innermost
    /// last, each with the instance run where it is generic.
    running: Vec<(Declaration, Option<Arc<Instance>>)>,
    /// Completed proofs share this read's budget, never another read's.
    proven_helpers: HashSet<Declaration>,
    /// Successful bounded helper reads, shared across lexical frames.
    pub(crate) helper_reads: usize,
    /// False where a call of a string helper stays unread.
    pub(crate) read_string_helpers: bool,
    /// CTRL-6: only a label follows configured implementations. For
    /// a label, remember whether we found one through its declarations.
    configured_label: Option<bool>,
    /// Selected ordinary results in the HIR currently being walked (SVC-13).
    /// This read may keep collections with unread entries for projection.
    composed: Option<&'a HashMap<*const Expr, Expr>>,
    /// FN-20: the parameters and locals of the value code being run, each
    /// with its value. Some only where [`condition_value`] or
    /// [`constant_argument`] reads: value functions are then run too.
    frame: Option<Frame>,
    /// The function parameters that the code being run can name. Apart from
    /// the frame, as a lambda numbers its own inputs from the first slot.
    functions: Functions,
    /// What says of the calls such a read runs what only the call decides.
    value_calls: Option<&'a dyn ValueCalls>,
    defaults: Option<&'a ResolveDefaults<'a>>,
    /// Set where the read stopped at what has no value whoever evaluates it:
    /// a failure (ERR-9), or a literal the run's provider checks (LEX-12).
    /// Unset, it stopped at what this reader does not run.
    no_value: bool,
}

/// FN-18: only a callback with configuration has different template
/// and declaration slots.
pub(crate) fn configured_callback<'p>(
    program: &'p Program,
    target: &Callee,
) -> Option<&'p Signature> {
    let (module, declaration) = target.declaration()?;
    let Detail::Callable(signature) = program.modules[module].details.get(declaration)? else {
        return None;
    };
    signature
        .parameters
        .iter()
        .any(|parameter| parameter.configuration)
        .then_some(signature)
}

/// FN-17, FN-18: place the template's ordinary inputs in declaration
/// slots, leaving configuration to its defaults or service options.
pub(crate) fn place_callback_slots(
    signature: &Signature,
    callee: &mut Callee,
    arguments: &mut Vec<Argument>,
) {
    let ordinary = signature
        .parameters
        .iter()
        .enumerate()
        .filter(|(_, parameter)| !parameter.configuration);
    for argument in arguments.iter_mut() {
        argument.parameter = argument
            .parameter
            .and_then(|index| ordinary.clone().nth(index).map(|(slot, _)| slot));
    }
    // SVC-3a items 2 and 3: each call of a service given
    // with options is a call that writes them.
    arguments.extend(callee.take_service_options(signature));
}

/// FN-18, FN-20, FN-19a: a constant condition borrows the written
/// arguments unless the supplied callback needs them placed again.
pub(crate) fn callback_arguments<'a>(
    program: &Program,
    target: &Callee,
    arguments: &'a [Argument],
) -> Cow<'a, [Argument]> {
    let Some(signature) = configured_callback(program, target) else {
        return Cow::Borrowed(arguments);
    };
    let mut placed = arguments.to_vec();
    place_callback_slots(signature, &mut target.clone(), &mut placed);
    Cow::Owned(placed)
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
}

/// What evaluating an expression where the call is compiled comes to.
pub(crate) enum Evaluated<T> {
    /// Its value.
    Value(T),
    /// It has none there: it reads what is no constant, it fails (ERR-9), or
    /// a provider is asked (NATIVE-7, LEX-12).
    None,
    /// This reader does not say: a form it does not run, or its bounds.
    Unsupported,
}

/// FN-20: what the condition of an `expect` line comes to with `values`
/// for the parameters it reads, as a constant's expression is evaluated
/// (UNIT-13), the value functions it calls included.
pub(crate) fn condition_value(
    program: &Program,
    calls: &dyn ValueCalls,
    condition: &Expr,
    generics: &[(Location, &GenericArgument)],
    values: Vec<(LocalId, Rc<Expr>)>,
) -> Evaluated<bool> {
    let mut reader = Reader::new(program);
    reader.read_string_helpers = false;
    // What a call gives as a constant names no parameter of its caller.
    let functions = values
        .iter()
        .filter(|(_, value)| matches!(value.kind, ExprKind::StaticCallable(_)))
        .map(|(slot, value)| {
            let supplied = Supplied::closed(Rc::clone(value));
            (*slot, supplied)
        });
    reader.functions = Rc::new(functions.collect());
    reader.frame = Some(
        values
            .into_iter()
            .map(|(id, value)| (id, Some(value)))
            .collect(),
    );
    reader.value_calls = Some(calls);
    match reader.scalar(condition, INPUT_DEPTH, generics) {
        Ok(ConstantValue::Bool(value)) => Evaluated::Value(value),
        Err(ConstInputFault::Unread) if reader.no_value => Evaluated::None,
        _ => Evaluated::Unsupported,
    }
}

/// FN-20, GEN-8: the compile-time constant a call gives a parameter, where
/// `argument` is one: what [`written_constant`] admits. That a value can be
/// worked out does not make it one: `if false { x } else { 0 }` reads `x`
/// all the same. Nor is one what reads a `zoned_datetime` written with no
/// offset (LEX-12); what names a zone is left to the run too.
pub(crate) fn constant_argument(
    program: &Program,
    calls: &dyn ValueCalls,
    argument: &Expr,
    defaults: Option<&ResolveDefaults<'_>>,
) -> Evaluated<Expr> {
    match written_constant(program, argument) {
        Evaluated::Value(()) => {}
        Evaluated::None => return Evaluated::None,
        Evaluated::Unsupported => return Evaluated::Unsupported,
    }
    let mut reader = Reader::new(program);
    reader.read_string_helpers = false;
    reader.frame = Some(Vec::new());
    reader.value_calls = Some(calls);
    reader.defaults = defaults;
    match reader.read(argument, INPUT_DEPTH, &[]) {
        Ok(value) => Evaluated::Value(value),
        Err(ConstInputFault::Unread) if reader.no_value => Evaluated::None,
        Err(_) => Evaluated::Unsupported,
    }
}

/// UNIT-13, GEN-8c: whether `value` is made of what a const expression is:
/// "of literals, enum members, constructors, other constants, and calls of
/// value functions and operators, and an `if`, on those". One is none that
/// names a parameter, a local, a generic value parameter (GEN-7) or a
/// connection, in a part that its evaluation skips among them.
fn written_constant(program: &Program, value: &Expr) -> Evaluated<()> {
    let mut constant = true;
    let mut supported = true;
    value.walk(&mut |part| {
        constant &= part.category != ValueCategory::Connection;
        match &part.kind {
            ExprKind::Literal(_)
            | ExprKind::EnumMember { .. }
            | ExprKind::Constant { .. }
            | ExprKind::Construct { .. }
            | ExprKind::Field { .. }
            | ExprKind::Index { .. }
            | ExprKind::Tuple(_)
            | ExprKind::Sequence(_)
            | ExprKind::Pairs(_)
            | ExprKind::Unary { .. }
            | ExprKind::Binary { .. }
            | ExprKind::If { .. }
            | ExprKind::Widen(_)
            | ExprKind::NullableValue(_) => {}
            // An arm of an `if`, or a value in braces. A block with a
            // statement has locals or does something.
            ExprKind::Block {
                statements, value, ..
            } => {
                constant &= statements.is_empty() && value.is_some();
            }
            ExprKind::Call { callee, .. } => match callee.declaration() {
                Some((module, at)) => {
                    constant &=
                        program.modules[module].declarations[at].kind.role() == Some(Role::Value);
                }
                // A function that a parameter holds is no constant (FN-17);
                // any other callee here is not settled.
                None => match callee {
                    Callee::Parameter { .. } => constant = false,
                    _ => supported = false,
                },
            },
            ExprKind::StaticCallable(callee) => match callee.as_ref() {
                Callee::Parameter { .. } => constant = false,
                Callee::Function { .. } | Callee::Candidate { .. } => {}
                // FN-14, FN-17: lexical captures and forwarded callables
                // come from the caller. The lambda's own inputs do not.
                Callee::Anonymous(function) => {
                    constant &= function.captures.is_empty();
                    crate::instance_set::walk_body_calls(&function.body, &mut |part| {
                        constant &= !matches!(
                            crate::instance_set::called_or_referenced(part),
                            Some(Callee::Parameter { .. })
                        );
                    });
                }
                _ => supported = false,
            },
            ExprKind::Local(_)
            | ExprKind::Narrowed(_)
            | ExprKind::GenericValue { .. }
            | ExprKind::PackEntry { .. }
            | ExprKind::BoundChild(_)
            | ExprKind::Endpoint { .. }
            | ExprKind::PackedEndpoint { .. }
            | ExprKind::EndpointOf(_)
            | ExprKind::ChildEndpoint { .. }
            | ExprKind::ChildEndpointOf(_)
            | ExprKind::CheckedChild { .. }
            | ExprKind::CheckedWindow(_)
            | ExprKind::CheckedWhole(_)
            | ExprKind::CheckedDelta(_)
            | ExprKind::Receive { .. }
            | ExprKind::ServiceMember { .. }
            | ExprKind::Capture { .. }
            | ExprKind::Captured { .. }
            | ExprKind::Eval { .. }
            | ExprKind::Publications(_)
            | ExprKind::Trace(_) => constant = false,
            _ => supported = false,
        }
    });
    match (constant, supported) {
        (false, _) => Evaluated::None,
        (true, true) => Evaluated::Value(()),
        (true, false) => Evaluated::Unsupported,
    }
}

/// Normalize a known value in an immediate anonymous call's lexical scope.
/// Preserve the usual builtin operation and reader budget checks.
pub(crate) fn immediate_value(
    program: &Program,
    expression: &Expr,
    generics: &[(Location, GenericArgument)],
    locals: &[(LocalId, Rc<Expr>)],
) -> Result<Expr, ConstInputFault> {
    let generics: Vec<_> = generics
        .iter()
        .map(|(at, argument)| (*at, argument))
        .collect();
    let mut reader = Reader::new(program);
    reader.locals = Some(locals);
    reader.read_string_helpers = false;
    reader.read(expression, INPUT_DEPTH, &generics)
}

/// SVC-13, EXPR-7: read a projection or operation with the ordinary
/// results the channel walk has already selected, under one reader budget.
pub(crate) fn composed_value(
    program: &Program,
    expression: &Expr,
    locals: &[(LocalId, Rc<Expr>)],
    results: &HashMap<*const Expr, Expr>,
) -> Option<Expr> {
    let mut reader = Reader::new(program);
    reader.locals = Some(locals);
    reader.read_string_helpers = false;
    reader.composed = Some(results);
    reader.read(expression, INPUT_DEPTH, &[]).ok()
}

/// EXPR-13, GEN-5, CTRL-6: read a configured label, including builtin
/// expressions around configured symbols. Leave other labels to the
/// source reader and the memoized placement check.
pub(crate) fn configured_label(
    program: &Program,
    expression: &Expr,
    instance: &[(Location, GenericArgument)],
) -> Option<Expr> {
    let mut configured = false;
    let mut indirect = false;
    expression.walk(&mut |part| {
        configured |= configured_call(part).is_some();
        indirect |= matches!(
            part.kind,
            ExprKind::Constant { .. } | ExprKind::Construct { .. }
        );
    });
    if !configured && !indirect {
        return None;
    }
    let mut reader = Reader::new(program);
    reader.read_string_helpers = false;
    reader.configured_label = Some(configured);
    let generics: Vec<_> = instance.iter().map(|(at, arg)| (*at, arg)).collect();
    let result = reader.read(expression, INPUT_DEPTH, &generics).ok()?;
    (reader.configured_label == Some(true)).then_some(result)
}

/// CTRL-6, TYPE-5, UNIT-8: typing a default can itself check a switch
/// label with a fresh reader. Leave nested speculative reads to the
/// ordinary defaults pass and its cycle check. Once typing returns, the
/// original reader follows further defaults with its own dependency stack.
fn early_label_default(
    program: &Program,
    field: crate::types::FieldRef,
    ty: &Type,
) -> Option<crate::hir::DefaultExpr> {
    use crate::FieldDefaultInstances;
    use std::cell::RefCell;

    thread_local! {
        static SPECIALIZING: RefCell<()> = const { RefCell::new(()) };
    }
    SPECIALIZING.with(|active| {
        // The borrow spans specialization and is released even on unwinding.
        let _guard = active.try_borrow_mut().ok()?;
        program.specialize_field_default(field, &[], ty)
    })
}

fn configured_call(expression: &Expr) -> Option<(Declaration, &[Argument])> {
    let ExprKind::Call {
        callee,
        form,
        arguments,
        ..
    } = &expression.kind
    else {
        return None;
    };
    let operands = match form {
        Form::Binary(_) => 2,
        Form::Unary(_) => 1,
        Form::Named | Form::Slice => return None,
    };
    (arguments.len() > operands).then_some((callee.declaration()?, arguments))
}

impl<'a> Reader<'a> {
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
            configured_label: None,
            composed: None,
            frame: None,
            value_calls: None,
            defaults: None,
            no_value: false,
        }
    }

    /// Check the whole input that used a helper, not only the root
    /// visited by that helper (UNIT-13). Independent inputs retain
    /// their own helper-use test while sharing the existing budgets.
    pub(crate) fn read_input(
        &mut self,
        expression: &Expr,
        depth: usize,
        generics: &[(Location, &GenericArgument)],
    ) -> Result<Expr, ConstInputFault> {
        let before = self.helper_reads;
        let value = self.read(expression, depth, generics)?;
        if self.helper_reads != before {
            let mut roots = Vec::new();
            expression.walk(&mut |value| match &value.kind {
                ExprKind::Constant {
                    module,
                    declaration,
                } => roots.push((*module, *declaration)),
                ExprKind::Call {
                    callee,
                    form: Form::Named,
                    ..
                } => {
                    if let Some(root) = callee.declaration() {
                        roots.push(root);
                    }
                }
                _ => {}
            });
            roots.sort_unstable();
            roots.dedup();
            for root in roots {
                self.helper_dependencies(root)?;
            }
        }
        Ok(value)
    }

    /// The constant that `declaration` comes down to where each only names
    /// the next (UNIT-13), and its expression. Such a name is a step of the
    /// read, and no expression inside another, so a chain of any length that
    /// the steps allow is read.
    fn named_last(
        &mut self,
        mut declaration: Declaration,
    ) -> Result<(Declaration, &'a Expr), ConstInputFault> {
        let mut seen = HashSet::new();
        loop {
            // UNIT-13 reports a constant that comes back to itself.
            if !seen.insert(declaration) {
                return Err(ConstInputFault::Unread);
            }
            let (module, position) = declaration;
            let program: &'a Program = self.program;
            let value = &program.modules[module]
                .constants
                .get(position)
                .and_then(Option::as_ref)
                .ok_or(ConstInputFault::Unread)?
                .value;
            let ExprKind::Constant {
                module,
                declaration: next,
            } = &value.kind
            else {
                return Ok((declaration, value));
            };
            self.steps_left = self
                .steps_left
                .checked_sub(1)
                .ok_or(ConstInputFault::ReaderLimit)?;
            declaration = (*module, *next);
        }
    }

    fn read_declaration(
        &mut self,
        declaration: Declaration,
        field: Option<usize>,
        value: &Expr,
        depth: usize,
        generics: &[(Location, &GenericArgument)],
    ) -> Result<Expr, ConstInputFault> {
        let dependency = (declaration, field);
        if self.reading.contains(&dependency) {
            // UNIT-8 and UNIT-13 report these dependency cycles themselves.
            return Err(ConstInputFault::Unread);
        }
        self.reading.push(dependency);
        // A followed declaration has its own lexical local IDs (UNIT-7,
        // UNIT-13). The immediate call's bindings do not belong to it.
        let locals = self.locals;
        self.locals = locals.map(|_| &[][..]);
        let frame = self.frame.take();
        self.frame = frame.as_ref().map(|_| Vec::new());
        let functions = std::mem::take(&mut self.functions);
        let read = self.read(value, depth, generics);
        self.functions = functions;
        self.frame = frame;
        self.locals = locals;
        self.reading.pop();
        read
    }

    pub(crate) fn read(
        &mut self,
        expression: &Expr,
        depth: usize,
        generics: &[(Location, &GenericArgument)],
    ) -> Result<Expr, ConstInputFault> {
        use ConstInputFault::{ReaderLimit, TextLimit, Unread};

        let next = depth.checked_sub(1).ok_or(ReaderLimit)?;
        self.steps_left = self.steps_left.checked_sub(1).ok_or(ReaderLimit)?;
        // Node identity distinguishes equal-span expressions in this walk.
        // No pointer is dereferenced or retained after the read.
        let expression = self
            .composed
            .and_then(|results| results.get(&std::ptr::from_ref(expression)))
            .unwrap_or(expression);
        if self.configured_label.is_some()
            && let Some((id, arguments)) = configured_call(expression)
        {
            self.configured_label = Some(true);
            return self.configured_result(id, arguments, next, generics);
        }
        if let Some(frame) = &self.frame {
            match &expression.kind {
                // LEX-12: the run's provider checks the zone a literal
                // names, and finds the offset one leaves out.
                ExprKind::Literal(Value::Temporal(literal)) if literal.zone.is_some() => {
                    return Err(self.fails());
                }
                ExprKind::Call { .. } => return self.call_value(expression, next, generics),
                // FN-17: a supplied function is fixed.
                ExprKind::StaticCallable(callee) => {
                    if let Callee::Parameter { parameter, .. } = callee.as_ref() {
                        return self
                            .supplied(*parameter)
                            .map(|supplied| (*supplied.function).clone())
                            .ok_or(Unread);
                    }
                    return Ok(expression.clone());
                }
                ExprKind::Local(local) | ExprKind::Narrowed(local) => {
                    let (_, value) = frame.iter().find(|(id, _)| id == local).ok_or(Unread)?;
                    // CTRL-11: only a nullable declaration starts with null.
                    let Some(value) = value else {
                        return match expression.ty {
                            Type::Nullable(_) => {
                                Ok(null_value(expression.ty.clone(), expression.at))
                            }
                            _ => Err(Unread),
                        };
                    };
                    let value = Rc::clone(value);
                    return self.read(&value, next, &[]);
                }
                ExprKind::Block {
                    statements,
                    value: Some(value),
                    ..
                } => {
                    // A `return` here would leave the function from inside
                    // an operand, which this reader does not follow.
                    if self.run(statements, next, generics)?.is_some() {
                        return Err(Unread);
                    }
                    return self.read(value, next, generics);
                }
                _ => {}
            }
        }
        let kind = match &expression.kind {
            ExprKind::Literal(value) => {
                if let Value::Str(text) = value {
                    self.text_left = self.text_left.checked_sub(text.len()).ok_or(TextLimit)?;
                }
                ExprKind::Literal(value.clone())
            }
            ExprKind::EnumMember {
                module,
                declaration,
                member,
            } => ExprKind::EnumMember {
                module: *module,
                declaration: *declaration,
                member: *member,
            },
            ExprKind::Local(local) | ExprKind::Narrowed(local) => {
                let locals = self.locals.ok_or(Unread)?;
                let (_, value) = locals.iter().find(|(id, _)| id == local).ok_or(Unread)?;
                return self.read(value, next, generics);
            }
            ExprKind::GenericValue { at, .. } => {
                let (_, GenericArgument::Constant(given)) = generics
                    .iter()
                    .find(|(parameter, _)| parameter == at)
                    .ok_or(Unread)?
                else {
                    return Err(Unread);
                };
                let value = given.value.literal().ok_or(Unread)?;
                if let Value::Str(text) = &value {
                    self.text_left = self.text_left.checked_sub(text.len()).ok_or(TextLimit)?;
                }
                ExprKind::Literal(value)
            }
            ExprKind::Constant {
                module,
                declaration,
            } => {
                let (named, value) = self.named_last((*module, *declaration))?;
                return self.read_declaration(named, None, value, next, &[]);
            }
            ExprKind::Call {
                callee,
                arguments,
                form: Form::Named,
                ..
            } if self.read_string_helpers && expression.ty == Type::Scalar(Scalar::Str) => {
                // UNIT-13: extend only a module constant's helper, retaining
                // the established zero-argument sole-return read first.
                let module_helper = self.reading.iter().any(|&((module, declaration), field)| {
                    field.is_none()
                        && self.program.modules[module].declarations[declaration].kind
                            == crate::DeclarationKind::Constant
                });
                if !arguments.is_empty() {
                    return if module_helper {
                        self.string_helper(callee, arguments, next, generics)
                    } else {
                        Err(Unread)
                    };
                }
                // Match the existing format reader's single-return string
                // helpers. A general compile-time call is tracked separately.
                let (module, declaration) = callee.declaration().ok_or(Unread)?;
                let owner = &self.program.modules[module];
                if owner.declarations[declaration].kind
                    != crate::DeclarationKind::Function(Role::Value)
                {
                    return Err(Unread);
                }
                let Some(Detail::Callable(signature)) = owner.details.get(declaration) else {
                    return Err(Unread);
                };
                if !signature.generics.is_empty() || !signature.parameters.is_empty() {
                    return Err(Unread);
                }
                let body = owner
                    .bodies
                    .get(declaration)
                    .and_then(Option::as_ref)
                    .ok_or(Unread)?;
                let [
                    Stmt::Return {
                        value: Some(returned),
                        ..
                    },
                ] = body.statements.as_slice()
                else {
                    return if module_helper {
                        self.string_helper(callee, arguments, next, generics)
                    } else {
                        Err(Unread)
                    };
                };
                return self.read_declaration((module, declaration), None, returned, next, &[]);
            }
            ExprKind::Tuple(parts) | ExprKind::Sequence(parts)
                if matches!(expression.ty, Type::Tuple(_) | Type::List { .. })
                    || (self.frame.is_some() && matches!(expression.ty, Type::Set(_))) =>
            {
                let parts = parts
                    .iter()
                    .map(|part| {
                        let mut value = self.collection_part(part, next, generics)?;
                        if let Type::Set(member) = &expression.ty {
                            self.prepare_key(member, &mut value)?;
                        }
                        Ok(value)
                    })
                    .collect::<Result<Vec<_>, ConstInputFault>>()?;
                if matches!(expression.kind, ExprKind::Tuple(_)) {
                    ExprKind::Tuple(parts)
                } else {
                    ExprKind::Sequence(parts)
                }
            }
            ExprKind::Pairs(entries) if matches!(expression.ty, Type::Dict { .. }) => {
                let entries = entries
                    .iter()
                    .map(|(key, value)| {
                        let mut key = self.collection_part(key, next, generics)?;
                        if self.value_calls.is_some()
                            && let Type::Dict { key: ty, .. } = &expression.ty
                        {
                            self.prepare_key(ty, &mut key)?;
                        }
                        Ok((key, self.collection_part(value, next, generics)?))
                    })
                    .collect::<Result<_, ConstInputFault>>()?;
                ExprKind::Pairs(entries)
            }
            ExprKind::Construct {
                module,
                declaration,
                arguments,
                ..
            } => {
                let Some(Detail::Struct(structure)) =
                    self.program.modules[*module].details.get(*declaration)
                else {
                    return Err(Unread);
                };
                // EXPR-2: what is written is evaluated in the order written,
                // and then what is left out.
                let mut written = Vec::with_capacity(arguments.len());
                for argument in arguments {
                    if let Some(position) = argument.parameter
                        && !written.iter().any(|(given, _)| *given == position)
                    {
                        written.push((position, self.read(&argument.value, next, generics)?));
                    }
                }
                let mut fields = Vec::with_capacity(structure.members.len());
                for (position, member) in structure.members.iter().enumerate() {
                    let value = if let Some(index) =
                        written.iter().position(|(given, _)| *given == position)
                    {
                        written.swap_remove(index).1
                    } else {
                        let default = member.default.ok_or(Unread)?;
                        let owner = &self.program.modules[default.module];
                        let early;
                        let value = if let Some(fields) = owner.defaults.get(default.declaration) {
                            fields
                                .get(default.field)
                                .and_then(Option::as_ref)
                                .ok_or(Unread)?
                        } else {
                            // CTRL-6, TYPE-5: the module publishes defaults after
                            // its bodies. Read a fixed field in its defining scope.
                            if self.configured_label.is_none()
                                || !matches!(owner.details.get(default.declaration),
                                    Some(Detail::Struct(read)) if read.generics.is_empty())
                            {
                                return Err(Unread);
                            }
                            early = early_label_default(self.program, default, &member.ty)
                                .ok_or(Unread)?;
                            &early
                        };
                        self.read_declaration(
                            (default.module, default.declaration),
                            Some(default.field),
                            &value.value,
                            next,
                            generics,
                        )?
                    };
                    fields.push(Argument {
                        parameter: Some(position),
                        pack: None,
                        value,
                    });
                }
                ExprKind::Construct {
                    module: *module,
                    declaration: *declaration,
                    arguments: fields,
                    infer_types: false,
                    defaulted: Vec::new(),
                    pending: crate::hir::PendingFields::default(),
                }
            }
            // TYPE-2: a date or clock property of a known value.
            ExprKind::Field { base, member } if !base.ty.scalar_properties().is_empty() => {
                let ConstantValue::Temporal(parts) = self.scalar(base, next, generics)? else {
                    return Err(Unread);
                };
                let property = base.ty.scalar_properties().get(*member).ok_or(Unread)?;
                ExprKind::Literal(Value::Int(parts.property(*property).ok_or(Unread)?))
            }
            ExprKind::Field { base, member } => {
                let ExprKind::Construct { arguments, .. } = self.read(base, next, generics)?.kind
                else {
                    return Err(Unread);
                };
                arguments
                    .into_iter()
                    .find(|argument| argument.parameter == Some(*member))
                    .ok_or(Unread)?
                    .value
                    .kind
            }
            ExprKind::Index { base, index } => {
                // The bounded const-input reader normalizes tuples, lists and dictionaries.
                if matches!(base.ty, Type::Dict { .. }) {
                    self.dictionary_entry(base, index, next, generics)?.kind
                } else if base.ty == Type::Scalar(Scalar::Str) {
                    // EXPR-7: an element of a `str` is a `str` of one character.
                    let ConstantValue::Str(text) = self.scalar(base, next, generics)? else {
                        return Err(Unread);
                    };
                    let ConstantValue::Int(position) = self.scalar(index, next, generics)? else {
                        return Err(Unread);
                    };
                    let character =
                        crate::hir::character_at(&text, position).ok_or_else(|| self.fails())?;
                    ExprKind::Literal(Value::Str(character))
                } else {
                    let (ExprKind::Tuple(entries) | ExprKind::Sequence(entries)) =
                        self.read(base, next, generics)?.kind
                    else {
                        return Err(Unread);
                    };
                    let ConstantValue::Int(position) = self.scalar(index, next, generics)? else {
                        return Err(Unread);
                    };
                    let position = crate::hir::resolve_index(position, entries.len())
                        .ok_or_else(|| self.fails())?;
                    entries.into_iter().nth(position).ok_or(Unread)?.kind
                }
            }
            ExprKind::NullableValue(inner) => self.read(inner, next, generics)?.kind,
            ExprKind::NullRead { value, .. } => {
                return self.null_read(expression, value, next, generics);
            }
            // TYPE-8, GEN-8: an instance boxes its typed payload explicitly.
            // Keep the box around even a null payload for FN-20 comparisons.
            ExprKind::Widen(inner) if expression.ty == Type::Scalar(Scalar::Any) => {
                if self.frame.is_none() {
                    return Err(Unread);
                }
                let mut payload = self.read(inner, next, generics)?;
                payload.ty = inner.ty.clone();
                ExprKind::Widen(Box::new(payload))
            }
            ExprKind::Widen(inner) => match self.scalar(inner, next, generics)? {
                ConstantValue::Int(value) => ExprKind::Literal(Value::Float(value as f64)),
                _ => return Err(Unread),
            },
            ExprKind::Block {
                statements,
                value: Some(value),
                ..
            } if statements.is_empty()
                || self.locals.is_some_and(|known| {
                    statements.iter().all(|statement| {
                        matches!(statement, Stmt::Declare { local, value: Some(_) }
                        if known.iter().any(|(id, _)| id == local))
                    })
                }) =>
            {
                // A known immutable declaration adds no effect to the
                // block's final expression (CTRL-10).
                return self.read(value, next, generics);
            }
            ExprKind::If {
                condition,
                then,
                otherwise,
                ..
            } => {
                let branch = match self.scalar(condition, next, generics)? {
                    ConstantValue::Bool(true) => then,
                    ConstantValue::Bool(false) => otherwise.as_ref().ok_or(Unread)?,
                    _ => return Err(Unread),
                };
                return self.read(branch, next, generics);
            }
            _ => return self.operation(expression, next, generics),
        };
        if matches!(kind, ExprKind::Unread) {
            return Err(Unread);
        }
        Ok(Expr {
            kind,
            at: expression.at,
            ty: expression.ty.clone(),
            category: ValueCategory::Value,
            widened: false,
        })
    }

    /// ERR-12: a `T?` read as its T, `expression`, is the value it holds. A
    /// null fails the read, and so has no value here (ERR-9). Apart from
    /// [`Self::read`], whose stack frame each nested read repeats.
    fn null_read(
        &mut self,
        expression: &Expr,
        value: &Expr,
        depth: usize,
        generics: &[(Location, &GenericArgument)],
    ) -> Result<Expr, ConstInputFault> {
        let mut held = self.read(value, depth, generics)?;
        if matches!(held.kind, ExprKind::Literal(Value::Null)) {
            return Err(self.fails());
        }
        held.at = expression.at;
        held.ty = expression.ty.clone();
        Ok(held)
    }

    /// TYPE-1, TYPE-8: insertion can fail even when nothing reads the
    /// collection. Make implicit boxes explicit so a key keeps the type of
    /// every payload, including an empty collection inside another value.
    fn prepare_key(&mut self, expected: &Type, value: &mut Expr) -> Result<(), ConstInputFault> {
        use crate::constant::non_null;
        use ConstInputFault::Unread;

        let calls = self.value_calls.ok_or(Unread)?;
        // TYPE-25: a projected collection can also be a struct field.
        // Comparing all fields would distinguish equal keys.
        if expected.any_part(&|ty| matches!(ty, Type::Keyed(..)), &|_| false) {
            return Err(Unread);
        }
        if expected.is_any_box() {
            if matches!(expected, Type::Nullable(_))
                && matches!(value.kind, ExprKind::Literal(Value::Null))
            {
                return Ok(());
            }
            if !matches!(value.kind, ExprKind::Widen(_)) {
                let ty = if value.ty.is_any_box() {
                    self.box_type(value, value)?.ok_or(Unread)?
                } else if matches!(expected, Type::Nullable(_)) {
                    non_null(&value.ty).clone()
                } else {
                    value.ty.clone()
                };
                // Move the payload into its box without copying the tree.
                let slot = null_value(Type::Scalar(Scalar::Any), value.at);
                let mut payload = std::mem::replace(value, slot);
                payload.ty = ty;
                value.kind = ExprKind::Widen(Box::new(payload));
            }
            let ExprKind::Widen(payload) = &mut value.kind else {
                return Err(Unread);
            };
            let ty = payload.ty.clone();
            if ty.is_any_box() || ty.identity().is_none() {
                return Err(Unread);
            }
            if !calls.stable_key(&ty).ok_or(Unread)? {
                return Err(self.fails());
            }
            return self.prepare_key(&ty, payload);
        }
        match (non_null(expected), &mut value.kind) {
            (_, ExprKind::Literal(_) | ExprKind::EnumMember { .. }) => {}
            (Type::Tuple(types), ExprKind::Tuple(parts)) if types.len() == parts.len() => {
                for (ty, part) in types.iter().zip(parts) {
                    self.prepare_key(ty, part)?;
                }
            }
            (Type::List { element, .. } | Type::Set(element), ExprKind::Sequence(parts)) => {
                for part in parts {
                    self.prepare_key(element, part)?;
                }
            }
            (Type::Dict { key, value: ty }, ExprKind::Pairs(entries)) => {
                for (k, v) in entries {
                    self.prepare_key(key, k)?;
                    self.prepare_key(ty, v)?;
                }
            }
            (_, ExprKind::Construct { arguments, .. }) => {
                // TYPE-1: an abstract field can hold a concrete descendant.
                if !calls.stable_key(&value.ty).ok_or(Unread)? {
                    return Err(self.fails());
                }
                let fields = calls.key_fields(non_null(&value.ty)).ok_or(Unread)?;
                for field in arguments {
                    let ty = fields.get(field.parameter.ok_or(Unread)?).ok_or(Unread)?;
                    self.prepare_key(ty, &mut field.value)?;
                }
            }
            _ => return Err(Unread),
        }
        Ok(())
    }

    /// EXPR-7, SVC-13: after the channel walk counts the operands, retain a
    /// collection's shape and known entries without retaining unread code.
    fn collection_part(
        &mut self,
        part: &Expr,
        depth: usize,
        generics: &[(Location, &GenericArgument)],
    ) -> Result<Expr, ConstInputFault> {
        match self.read(part, depth, generics) {
            Err(ConstInputFault::Unread) if self.composed.is_some() => Ok(Expr {
                kind: ExprKind::Unread,
                at: part.at,
                ty: part.ty.clone(),
                category: ValueCategory::Value,
                widened: false,
            }),
            result => result,
        }
    }

    /// EXPR-13, GEN-7 I8: evaluate the arguments in the caller's instance.
    /// A single return sees only the implementation's own parameters.
    fn configured_result(
        &mut self,
        id: Declaration,
        arguments: &[Argument],
        depth: usize,
        generics: &[(Location, &GenericArgument)],
    ) -> Result<Expr, ConstInputFault> {
        use ConstInputFault::Unread;
        if !matches!(
            self.program.modules[id.0].declarations[id.1].kind,
            crate::DeclarationKind::Implementation(Role::Value, _)
        ) || self.reading.contains(&(id, None))
        {
            return Err(Unread);
        }
        let body = self.callable_body(id, arguments.len())?;
        let [
            Stmt::Return {
                value: Some(result),
                ..
            },
        ] = body.statements.as_slice()
        else {
            return Err(Unread);
        };
        let locals = self.bind_arguments(arguments, depth, generics)?;
        self.reading.push((id, None));
        let read = self.in_local_scope(result, depth, &locals);
        self.reading.pop();
        read
    }

    /// Only a fixed signature with one ordinary argument per parameter
    /// can be read without instantiation or mutable places (FN-8, FN-15).
    fn callable_body(
        &self,
        (module, declaration): Declaration,
        arity: usize,
    ) -> Result<&'a Body, ConstInputFault> {
        use ConstInputFault::Unread;
        let owner = &self.program.modules[module];
        let Some(Detail::Callable(signature)) = owner.details.get(declaration) else {
            return Err(Unread);
        };
        if !signature.generics.is_empty()
            || signature.parameters.len() != arity
            || signature
                .parameters
                .iter()
                .any(|p| p.var || p.reference || p.pack.is_some())
        {
            return Err(Unread);
        }
        owner
            .bodies
            .get(declaration)
            .and_then(Option::as_ref)
            .ok_or(Unread)
    }

    /// UNIT-7: read arguments in the caller before binding them to the
    /// callee's local IDs. The checked arity is also the slot bound.
    fn bind_arguments(
        &mut self,
        arguments: &[Argument],
        depth: usize,
        generics: &[(Location, &GenericArgument)],
    ) -> Result<Vec<(LocalId, Rc<Expr>)>, ConstInputFault> {
        use ConstInputFault::{ReaderLimit, Unread};
        if arguments.len() > self.steps_left {
            return Err(ReaderLimit);
        }
        let mut locals = Vec::with_capacity(arguments.len());
        for argument in arguments {
            let slot = argument.parameter.ok_or(Unread)?;
            if argument.pack.is_some()
                || slot >= arguments.len()
                || locals.iter().any(|(id, _)| *id == slot)
            {
                return Err(Unread);
            }
            locals.push((slot, Rc::new(self.read(&argument.value, depth, generics)?)));
        }
        Ok(locals)
    }

    /// Read the straight-line string helper of a module constant (UNIT-13).
    /// Calls with effects, mutation, packs or generic bodies stay unread.
    fn string_helper(
        &mut self,
        callee: &Callee,
        arguments: &[Argument],
        depth: usize,
        generics: &[(Location, &GenericArgument)],
    ) -> Result<Expr, ConstInputFault> {
        use ConstInputFault::{ReaderLimit, Unread};

        let (module, declaration) = callee.declaration().ok_or(Unread)?;
        let owner = &self.program.modules[module];
        if owner.declarations[declaration].kind != crate::DeclarationKind::Function(Role::Value)
            || self.reading.contains(&((module, declaration), None))
        {
            return Err(Unread);
        }
        let body = self.callable_body((module, declaration), arguments.len())?;
        let Some((
            Stmt::Return {
                value: Some(returned),
                ..
            },
            statements,
        )) = body.statements.split_last()
        else {
            return Err(Unread);
        };
        if statements.iter().any(|statement| {
            !matches!(statement, Stmt::Declare { local, value: Some(_) }
                if body.locals.get(*local).is_some_and(|l| l.kind == crate::LocalKind::Let))
        }) {
            return Err(Unread);
        }
        let root = self
            .reading
            .iter()
            .find_map(|&((unit, member), field)| {
                (field.is_none()
                    && self.program.modules[unit].declarations[member].kind
                        == crate::DeclarationKind::Constant)
                    .then_some((unit, member))
            })
            .ok_or(Unread)?;
        self.helper_dependencies(root)?;
        let bindings = arguments.len().saturating_add(statements.len());
        if bindings > self.steps_left {
            return Err(ReaderLimit);
        }
        let mut locals = self.bind_arguments(arguments, depth, generics)?;
        self.reading.push(((module, declaration), None));
        let read = (|| {
            for statement in statements {
                self.steps_left = self.steps_left.checked_sub(1).ok_or(ReaderLimit)?;
                let Stmt::Declare {
                    local,
                    value: Some(value),
                } = statement
                else {
                    return Err(Unread);
                };
                let value = self.in_local_scope(value, depth, &locals)?;
                locals.push((*local, Rc::new(value)));
            }
            self.in_local_scope(returned, depth, &locals)
        })();
        self.reading.pop();
        if read.is_ok() {
            // Every call already spent a traversal step, bounding this count.
            self.helper_reads += 1;
        }
        read
    }

    /// UNIT-13 follows written dependencies, including an unselected branch.
    /// Prove only this reader's fixed helper subset; the final cycle pass
    /// still reports failures and handles the rest of the language.
    fn helper_dependencies(&mut self, root: Declaration) -> Result<(), ConstInputFault> {
        use ConstInputFault::{ReaderLimit, Unread};
        if self.proven_helpers.contains(&root) {
            return Ok(());
        }
        let mut active = HashSet::new();
        let mut done = HashSet::new();
        let mut pending = vec![(root, INPUT_DEPTH, false)];
        while let Some((declaration, depth, leaving)) = pending.pop() {
            if leaving {
                active.remove(&declaration);
                done.insert(declaration);
                continue;
            }
            if done.contains(&declaration) {
                continue;
            }
            if !active.insert(declaration) {
                return Err(Unread);
            }
            let next = depth.checked_sub(1).ok_or(ReaderLimit)?;
            self.steps_left = self.steps_left.checked_sub(1).ok_or(ReaderLimit)?;
            let dependencies = self.helper_edges(declaration)?;
            pending.push((declaration, depth, true));
            pending.extend(dependencies.into_iter().map(|dep| (dep, next, false)));
        }
        self.proven_helpers.insert(root);
        Ok(())
    }

    /// Gather only dependencies whose declaration and lexical body are fixed.
    fn helper_edges(
        &mut self,
        (module, declaration): Declaration,
    ) -> Result<Vec<Declaration>, ConstInputFault> {
        use ConstInputFault::{ReaderLimit, Unread};
        let program = self.program;
        let owner = &program.modules[module];
        let declared = &owner.declarations[declaration];
        // Nominal storage and implicit defaults have their own dependency
        // rules. This small helper reader does not prove those declarations.
        let opaque_type = |ty: &Type| {
            ty.any_part(
                &|part| {
                    matches!(
                        part,
                        Type::Named { .. }
                            | Type::Parameter { .. }
                            | Type::PackMember { .. }
                            | Type::Function(_)
                            | Type::Unknown
                    )
                },
                &|_| false,
            )
        };
        let (body, value, locals) = match &owner.details[declaration] {
            Detail::Constant(ty) if !opaque_type(ty) => {
                let value = owner
                    .constants
                    .get(declaration)
                    .and_then(Option::as_ref)
                    .ok_or(Unread)?;
                (None, Some(&value.value), value.locals.as_slice())
            }
            Detail::Callable(signature)
                if declared.kind == crate::DeclarationKind::Function(Role::Value)
                    && signature.generics.is_empty()
                    && signature.parameters.iter().all(|p| {
                        !p.var
                            && !p.reference
                            && p.pack.is_none()
                            && !p.has_default
                            && !opaque_type(&p.ty)
                    }) =>
            {
                let body = owner
                    .bodies
                    .get(declaration)
                    .and_then(Option::as_ref)
                    .ok_or(Unread)?;
                (Some(body), None, body.locals.as_slice())
            }
            _ => return Err(Unread),
        };
        if locals.iter().any(|local| opaque_type(&local.ty)) {
            return Err(Unread);
        }
        let mut dependencies = Vec::new();
        let mut fault = None;
        let mut visit = |value: &Expr| {
            let Some(remaining) = self.steps_left.checked_sub(1) else {
                fault = Some(ReaderLimit);
                return;
            };
            self.steps_left = remaining;
            if opaque_type(&value.ty) {
                fault = Some(Unread);
            }
            match &value.kind {
                ExprKind::Constant {
                    module,
                    declaration,
                } => dependencies.push((*module, *declaration)),
                ExprKind::Call {
                    callee,
                    form: Form::Named,
                    ..
                } => match callee.declaration() {
                    Some(called)
                        if program.modules[called.0].declarations[called.1].kind
                            == crate::DeclarationKind::Function(Role::Value) =>
                    {
                        dependencies.push(called)
                    }
                    _ => fault = Some(Unread),
                },
                ExprKind::Call { .. } if !builtin_operation(program, value) => fault = Some(Unread),
                _ => {}
            }
        };
        if let Some(body) = body {
            crate::hir::walk_statements(&body.statements, &mut visit);
        }
        if let Some(value) = value {
            value.walk(&mut visit);
        }
        if let Some(fault) = fault {
            return Err(fault);
        }
        // Resolved names also cover constant reads in local annotations and
        // other written positions not retained as expression operands.
        for (id, _, used) in owner.resolved_names() {
            if id != declared.typing_owner() {
                continue;
            }
            self.steps_left = self.steps_left.checked_sub(1).ok_or(ReaderLimit)?;
            if let Binding::Declarations {
                module,
                declarations,
            } = &used.binding
            {
                dependencies.extend(declarations.iter().filter_map(|&declaration| {
                    (program.modules[*module].declarations[declaration].kind
                        == crate::DeclarationKind::Constant)
                        .then_some((*module, declaration))
                }));
            }
        }
        dependencies.sort_unstable();
        dependencies.dedup();
        Ok(dependencies)
    }

    /// Borrow one lexical frame without resetting the shared reader budgets.
    fn in_local_scope(
        &mut self,
        expression: &Expr,
        depth: usize,
        locals: &[(LocalId, Rc<Expr>)],
    ) -> Result<Expr, ConstInputFault> {
        let mut scope = Reader {
            program: self.program,
            locals: Some(locals),
            steps_left: self.steps_left,
            text_left: self.text_left,
            reading: self.reading.clone(),
            running: Vec::new(),
            functions: Functions::default(),
            proven_helpers: self.proven_helpers.clone(),
            helper_reads: self.helper_reads,
            read_string_helpers: self.read_string_helpers,
            configured_label: self.configured_label,
            composed: None,
            frame: None,
            value_calls: None,
            defaults: None,
            no_value: false,
        };
        let read = scope.read(expression, depth, &[]);
        self.steps_left = scope.steps_left;
        self.text_left = scope.text_left;
        self.proven_helpers = scope.proven_helpers;
        self.helper_reads = scope.helper_reads;
        read
    }

    fn scalar(
        &mut self,
        value: &Expr,
        depth: usize,
        generics: &[(Location, &GenericArgument)],
    ) -> Result<ConstantValue, ConstInputFault> {
        match self.read(value, depth, generics)?.kind {
            ExprKind::Literal(literal) => Ok(literal.into()),
            _ => Err(ConstInputFault::Unread),
        }
    }

    /// An ordinary dictionary supplies its last entry for a key (EXPR-7,
    /// EXPR-9). An unread key could replace earlier entries.
    fn dictionary_entry(
        &mut self,
        base: &Expr,
        index: &Expr,
        depth: usize,
        generics: &[(Location, &GenericArgument)],
    ) -> Result<Expr, ConstInputFault> {
        use ConstInputFault::Unread;

        let ExprKind::Pairs(entries) = self.read(base, depth, generics)?.kind else {
            return Err(Unread);
        };
        let mut index = self.read(index, depth, generics)?;
        // EXPR-7, TYPE-8: a lookup boxes the same parts as insertion.
        // Other readers have no layout queries and compare like types only.
        let prepared = self.value_calls.is_some();
        if prepared {
            let Type::Dict { key, .. } = &base.ty else {
                return Err(Unread);
            };
            self.prepare_key(key, &mut index)?;
        } else if index.ty == Type::Scalar(Scalar::Any) {
            return Err(Unread);
        }
        let mut wanted = String::new();
        key_value(&index, &mut wanted)?;
        let mut read = String::new();
        let mut compared = true;
        for (key, value) in entries.into_iter().rev() {
            if matches!(key.kind, ExprKind::Unread) {
                return Err(Unread);
            }
            if !prepared && key.ty != index.ty {
                compared = false;
                continue;
            }
            read.clear();
            key_value(&key, &mut read)?;
            if read == wanted {
                return Ok(value);
            }
        }
        // EXPR-7: a key the dictionary does not hold fails.
        Err(if compared { self.fails() } else { Unread })
    }

    /// Records that what is read has no value, and gives the fault that ends
    /// the read.
    fn fails(&mut self) -> ConstInputFault {
        self.no_value = true;
        ConstInputFault::Unread
    }

    /// TYPE-8, GEN-8: a generic value can retain the slot type `any`
    /// after its literal is known. The literal then identifies the payload.
    fn box_type(&self, operand: &Expr, read: &Expr) -> Result<Option<Type>, ConstInputFault> {
        if let ExprKind::Widen(payload) = &read.kind {
            return Ok(Some(payload.ty.clone()));
        }
        let optional = matches!(operand.ty, Type::Nullable(_));
        if optional && matches!(read.kind, ExprKind::Literal(Value::Null)) {
            return Ok(None);
        }
        let ty = if optional {
            crate::constant::non_null(&read.ty)
        } else {
            &read.ty
        };
        if *ty == Type::Scalar(Scalar::Any) {
            let ExprKind::Literal(value) = &read.kind else {
                return Err(ConstInputFault::Unread);
            };
            return crate::constant::given_type(self.program, &value.clone().into())
                .map(Some)
                .ok_or(ConstInputFault::Unread);
        }
        Ok(Some(ty.clone()))
    }

    fn operation(
        &mut self,
        value: &Expr,
        depth: usize,
        generics: &[(Location, &GenericArgument)],
    ) -> Result<Expr, ConstInputFault> {
        use ConstInputFault::Unread;

        if !builtin_operation(self.program, value) {
            return Err(Unread);
        }
        let calculated = if value.ty == Type::Scalar(Scalar::Str)
            && matches!(value.kind.binary(), Some((BinaryOperator::Add, _, _)))
        {
            ConstantValue::Str(self.concatenation(value, depth, generics)?)
        } else if self.frame.is_some()
            && let Some((
                operator @ (BinaryOperator::Equal | BinaryOperator::NotEqual),
                left,
                right,
            )) = value.kind.binary()
        {
            // TYPE-8, TYPE-14, FN-20: an optional box can be absent.
            // A required box preserves a nullable payload's type.
            let a = self.read(left, depth, generics)?;
            let b = self.read(right, depth, generics)?;
            let boxed = left.ty.is_any_box() || right.ty.is_any_box();
            let equal = if boxed && self.box_type(left, &a)? != self.box_type(right, &b)? {
                ConstantValue::Bool(false)
            } else {
                equal_values(&a, &b).ok_or(Unread)?
            };
            match equal {
                ConstantValue::Bool(equal) => {
                    ConstantValue::Bool(equal == (operator == BinaryOperator::Equal))
                }
                _ => return Err(Unread),
            }
        } else if let Some(binary) = value.kind.binary() {
            self.scalar_chain(binary, depth, generics)?
        } else if let Some((operator, operand)) = value.kind.unary() {
            let operand = self.scalar(operand, depth, generics)?;
            let value = crate::constant::negated_or_not(operator, &operand);
            // NUM-2, OPS-10: the least of a type has no negation in it.
            if matches!(value, ConstantValue::Unevaluated)
                && matches!(operand, ConstantValue::Int(_) | ConstantValue::Duration(_))
            {
                return Err(self.fails());
            }
            value
        } else {
            return Err(Unread);
        };
        Ok(Expr {
            kind: ExprKind::Literal(calculated.literal().ok_or(Unread)?),
            at: value.at,
            ty: value.ty.clone(),
            category: ValueCategory::Value,
            widened: false,
        })
    }

    /// EXPR-1, UNIT-13: fold left-associated builtin operations in source
    /// order. Each inner link spends a step without nesting another read.
    fn scalar_chain(
        &mut self,
        (operator, mut left, right): (BinaryOperator, &Expr, &Expr),
        depth: usize,
        generics: &[(Location, &GenericArgument)],
    ) -> Result<ConstantValue, ConstInputFault> {
        let mut links = Vec::new();
        // Only value-call frames use this shortcut. Other reads can replace
        // an inner expression with a composed result or a configured label.
        while self.frame.is_some()
            && let Some((op, first, second)) = left.kind.binary()
            && builtin_operation(self.program, left)
            // Leave string concatenation and boxed equality to operation.
            && left.ty != Type::Scalar(Scalar::Str)
            && !matches!(op, BinaryOperator::Equal | BinaryOperator::NotEqual)
        {
            self.step()?;
            links.push((op, second));
            left = first;
        }
        let mut result = self.scalar(left, depth, generics)?;
        for (op, operand) in links.into_iter().rev().chain([(operator, right)]) {
            // EXPR-6: skip the right operand only for this link.
            if matches!(
                (&result, op),
                (ConstantValue::Bool(false), BinaryOperator::And)
                    | (ConstantValue::Bool(true), BinaryOperator::Or)
            ) {
                continue;
            }
            let right = self.scalar(operand, depth, generics)?;
            let value = crate::constant::combined(op, &result, &right);
            if matches!(value, ConstantValue::Unevaluated) {
                return Err(if crate::constant::fails(op, &result, &right) {
                    self.fails()
                } else {
                    ConstInputFault::Unread
                });
            }
            result = value;
        }
        Ok(result)
    }

    /// The components of one joined pattern share the same depth budget.
    fn concatenation(
        &mut self,
        value: &Expr,
        depth: usize,
        generics: &[(Location, &GenericArgument)],
    ) -> Result<String, ConstInputFault> {
        let mut text = String::new();
        let mut pending = vec![value];
        while let Some(piece) = pending.pop() {
            if piece.ty == Type::Scalar(Scalar::Str)
                && builtin_operation(self.program, piece)
                && let Some((BinaryOperator::Add, left, right)) = piece.kind.binary()
            {
                self.steps_left = self
                    .steps_left
                    .checked_sub(1)
                    .ok_or(ConstInputFault::ReaderLimit)?;
                pending.extend([right, left]);
            } else {
                let ConstantValue::Str(piece) = self.scalar(piece, depth, generics)? else {
                    return Err(ConstInputFault::Unread);
                };
                text.push_str(&piece);
            }
        }
        Ok(text)
    }

    /// The function that the parameter at `slot` holds, where the code being
    /// run can name it.
    fn supplied(&self, slot: LocalId) -> Option<Supplied> {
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
    fn call_value(
        &mut self,
        expression: &Expr,
        depth: usize,
        generics: &[(Location, &GenericArgument)],
    ) -> Result<Expr, ConstInputFault> {
        use ConstInputFault::Unread;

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
        let ExprKind::Call {
            callee, arguments, ..
        } = &expression.kind
        else {
            return Err(Unread);
        };
        // FN-14, FN-19a.3: a direct anonymous call in a constant
        // guard can close over constants already substituted by the typer.
        if let Callee::Anonymous(function) = callee
            && function.captures.is_empty()
        {
            let (frame, functions) = self.argument_values(arguments, depth, generics)?;
            let caller = self.frame.replace(frame);
            let outer = std::mem::replace(&mut self.functions, Rc::new(functions));
            let result = self.body_value(&[], &function.body, depth, generics);
            self.functions = outer;
            self.frame = caller;
            return result;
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
                let caller = self.frame.replace(frame);
                let lexical = Rc::clone(&supplied.lexical);
                let outer = std::mem::replace(&mut self.functions, lexical);
                let result = self.body_value(&[], &function.body, depth, &[]);
                self.functions = outer;
                self.frame = caller;
                return result;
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
        let instance = self.value_calls.and_then(|calls| calls.instance(reference));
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
    fn run(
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
    fn step(&mut self) -> Result<(), ConstInputFault> {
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

/// `null` of the type `ty`.
pub(crate) fn null_value(ty: Type, at: Location) -> Expr {
    Expr::unsettled(ExprKind::Literal(Value::Null), ty, at)
}

/// Whether two read values are equal (OPS-2): enum members by the member
/// (TYPE-7), `null` with `null` alone (TYPE-14), and scalars by core's rule.
/// `None` where this reader does not say.
fn equal_values(left: &Expr, right: &Expr) -> Option<ConstantValue> {
    // TYPE-8: the caller has already compared the contained types.
    let [left, right] = [left, right].map(|read| match &read.kind {
        ExprKind::Widen(payload) => payload.as_ref(),
        _ => read,
    });
    let null = |value: &Expr| matches!(value.kind, ExprKind::Literal(Value::Null));
    let equal = match (&left.kind, &right.kind) {
        _ if null(left) || null(right) => null(left) && null(right),
        (
            ExprKind::EnumMember {
                module,
                declaration,
                member,
            },
            ExprKind::EnumMember {
                module: other_module,
                declaration: other_declaration,
                member: other_member,
            },
        ) if (module, declaration) == (other_module, other_declaration) => member == other_member,
        (ExprKind::Literal(left), ExprKind::Literal(right)) => {
            return Some(crate::constant::combined(
                BinaryOperator::Equal,
                &left.clone().into(),
                &right.clone().into(),
            ));
        }
        _ => return None,
    };
    Some(ConstantValue::Bool(equal))
}

/// COLL-1: true for one of core's own candidates of its `len`.
fn is_core_length(program: &Program, callee: &Callee) -> bool {
    let Callee::Candidate {
        operator, module, ..
    } = callee
    else {
        return false;
    };
    program.core() == Some(*module)
        && operator.0 == *module
        && program.modules[operator.0].declarations[operator.1].name == "len"
}

/// A user's named candidate can run value code. Fold only the checked
/// builtin arithmetic and Core's OPS-12 comparison defaults, with no
/// opaque configuration operands or program-supplied overrides.
pub(crate) fn builtin_operation(program: &Program, value: &Expr) -> bool {
    match &value.kind {
        ExprKind::Binary { .. } | ExprKind::Unary { .. } => true,
        ExprKind::Call {
            callee,
            form,
            arguments,
            ..
        } => {
            let arity = match form {
                Form::Binary(_) => 2,
                Form::Unary(_) => 1,
                Form::Named | Form::Slice => return false,
            };
            if arguments.len() != arity {
                return false;
            }
            let Callee::Candidate {
                module,
                declaration,
                requirements,
                ..
            } = callee
            else {
                return false;
            };
            let comparison = match form {
                Form::Binary(
                    op @ (BinaryOperator::Equal
                    | BinaryOperator::NotEqual
                    | BinaryOperator::Less
                    | BinaryOperator::LessEqual
                    | BinaryOperator::Greater
                    | BinaryOperator::GreaterEqual),
                ) => Some(*op),
                _ => None,
            };
            is_builtin_candidate(
                program,
                *module,
                *declaration,
                requirements,
                comparison,
                &[],
                &mut Vec::new(),
            )
        }
        _ => false,
    }
}

/// True when `(module, declaration)` is Core's native value candidate,
/// or an HGL implementation in Core whose body and resolved requirements
/// implement Core's OPS-12 comparison semantics for `comparison`.
fn is_builtin_candidate(
    program: &Program,
    module: usize,
    declaration: usize,
    requirements: &[Answer],
    comparison: Option<BinaryOperator>,
    supplied_slots: &[usize],
    visiting: &mut Vec<usize>,
) -> bool {
    let Some(core) = program.core() else {
        return false;
    };
    if module != core || visiting.contains(&declaration) {
        return false;
    }
    let owner = &program.modules[core];
    let Some(declared) = owner.declarations.get(declaration) else {
        return false;
    };
    match declared.kind {
        crate::DeclarationKind::NativeCandidate(Role::Value, Some(operator)) => {
            operator.module == core
                && owner
                    .declarations
                    .get(operator.declaration)
                    .is_some_and(|op| comparison.is_none_or(|wanted| op.name == wanted.identity()))
                && comparison.is_none_or(|_| {
                    exact_comparison_omitted_defaults(program, core, declaration, supplied_slots)
                })
                && requirements.iter().all(|answer| {
                    matches!(
                        answer,
                        Answer::Candidate {
                            module,
                            declaration,
                            requirements,
                            ..
                        } if is_builtin_candidate(program, *module, *declaration, requirements, None, &[], visiting)
                    )
                })
        }
        crate::DeclarationKind::Implementation(Role::Value, Some(operator)) => {
            let Some(op) = comparison.filter(|op| {
                matches!(
                    op,
                    BinaryOperator::Equal
                        | BinaryOperator::NotEqual
                        | BinaryOperator::Less
                        | BinaryOperator::LessEqual
                        | BinaryOperator::Greater
                        | BinaryOperator::GreaterEqual
                )
            }) else {
                return false;
            };
            if operator.module != core
                || owner
                    .declarations
                    .get(operator.declaration)
                    .is_none_or(|decl| decl.name != op.identity())
                || !exact_comparison_omitted_defaults(program, core, declaration, supplied_slots)
            {
                return false;
            }
            visiting.push(declaration);
            let recognized = is_builtin_comparison_body(
                program,
                core,
                declaration,
                requirements,
                op,
                visiting,
            );
            visiting.pop();
            recognized
        }
        _ => false,
    }
}

/// Positional `(lhs, rhs)` slots of a binary comparison candidate; all
/// remaining parameters must be optional scalar defaults.
fn comparison_operand_slots(signature: &Signature) -> Option<(usize, usize)> {
    let mut positional = Vec::new();
    for (index, parameter) in signature.parameters.iter().enumerate() {
        if parameter.var || parameter.reference || parameter.pack.is_some() {
            return None;
        }
        if !parameter.configuration && !parameter.has_default {
            positional.push(index);
        } else if !parameter.has_default {
            return None;
        }
    }
    match positional.as_slice() {
        [lhs, rhs] => Some((*lhs, *rhs)),
        _ => None,
    }
}

/// True when every omitted non-operand option of `(core, declaration)` keeps
/// its exact comparison default (`0.0` for `abs`/`rel`, `false` for `utc`).
fn exact_comparison_omitted_defaults(
    program: &Program,
    core: usize,
    declaration: usize,
    supplied_slots: &[usize],
) -> bool {
    let owner = &program.modules[core];
    let Some(Detail::Callable(signature)) = owner.details.get(declaration) else {
        return false;
    };
    let Some((lhs, rhs)) = comparison_operand_slots(signature) else {
        return false;
    };
    signature.parameters.iter().enumerate().all(|(slot, _)| {
        slot == lhs
            || slot == rhs
            || supplied_slots.contains(&slot)
            || exact_comparison_default(program, core, declaration, slot)
    })
}

/// True when an optional parameter default preserves exact unconfigured
/// comparison semantics (`0.0` for `abs`/`rel`, `false` for `utc`).
fn exact_comparison_default(
    program: &Program,
    core: usize,
    declaration: usize,
    slot: usize,
) -> bool {
    let owner = &program.modules[core];
    let Some(Detail::Callable(signature)) = owner.details.get(declaration) else {
        return false;
    };
    let Some(parameter) = signature.parameters.get(slot) else {
        return false;
    };
    let Some(default) = owner
        .defaults
        .get(declaration)
        .and_then(|defaults| defaults.get(slot))
        .and_then(Option::as_ref)
    else {
        return false;
    };
    match (parameter.name.as_str(), &default.value.kind) {
        ("abs" | "rel", ExprKind::Literal(Value::Float(value))) => *value == 0.0,
        ("utc", ExprKind::Literal(Value::Bool(value))) => !*value,
        _ => false,
    }
}

/// Resolve a direct or required callee inside Core's HGL candidate body.
fn resolve_inner_callee<'a>(
    program: &'a Program,
    core: usize,
    callee: &'a Callee,
    requirements: &'a [Answer],
    expected_operator: &'static str,
) -> Option<(usize, &'a [Answer])> {
    let owner = &program.modules[core];
    match callee {
        Callee::Candidate {
            operator,
            module,
            declaration,
            requirements,
            ..
        } if *module == core
            && operator.0 == core
            && owner
                .declarations
                .get(operator.1)
                .is_some_and(|decl| decl.name == expected_operator) =>
        {
            Some((*declaration, requirements.as_slice()))
        }
        Callee::Required {
            operator,
            requirement,
            ..
        } if operator.0 == core
            && owner
                .declarations
                .get(operator.1)
                .is_some_and(|decl| decl.name == expected_operator) =>
        {
            let Some(Answer::Candidate {
                module,
                declaration,
                requirements,
                ..
            }) = requirements.get(*requirement)
            else {
                return None;
            };
            (*module == core).then_some((*declaration, requirements.as_slice()))
        }
        _ => None,
    }
}

/// True when `body` of `(core, declaration)` matches Core's OPS-12 comparison
/// semantics for `op` and all its resolved requirements stay in Core.
fn is_builtin_comparison_body(
    program: &Program,
    core: usize,
    declaration: usize,
    requirements: &[Answer],
    op: BinaryOperator,
    visiting: &mut Vec<usize>,
) -> bool {
    let owner = &program.modules[core];
    let Some(Detail::Callable(signature)) = owner.details.get(declaration) else {
        return false;
    };
    let Some(body) = owner.bodies.get(declaration).and_then(Option::as_ref) else {
        return false;
    };
    let Some((lhs, rhs)) = comparison_operand_slots(signature) else {
        return false;
    };
    if requirements
        .iter()
        .any(|answer| !matches!(answer, Answer::Candidate { module, .. } if *module == core))
    {
        return false;
    }

    match (op, body.statements.as_slice()) {
        (
            BinaryOperator::Equal | BinaryOperator::Less | BinaryOperator::Greater,
            [
                Stmt::Return {
                    value: Some(expr), ..
                },
            ],
        ) => {
            let expected = match op {
                BinaryOperator::Equal => "equivalent",
                BinaryOperator::Less => "less",
                BinaryOperator::Greater => "greater",
                _ => unreachable!(),
            };
            if cmp_outcome_member_check(program, core, expr, |target| {
                is_cmp_outcome_of_compare(program, core, target, lhs, rhs, requirements, visiting)
            }) == Some(expected)
            {
                return true;
            }
            op == BinaryOperator::Equal
                && is_forwarded_comparison_call(
                    program,
                    core,
                    declaration,
                    signature,
                    expr,
                    (lhs, rhs),
                    BinaryOperator::Equal,
                    true,
                    requirements,
                    visiting,
                )
        }
        (
            BinaryOperator::LessEqual | BinaryOperator::GreaterEqual,
            [
                Stmt::Declare {
                    local: outcome,
                    value: Some(init),
                },
                Stmt::Return {
                    value: Some(expr), ..
                },
            ],
        ) => {
            if !is_cmp_outcome_of_compare(program, core, init, lhs, rhs, requirements, visiting) {
                return false;
            }
            let Some((BinaryOperator::Or, left, right)) = expr.kind.binary() else {
                return false;
            };
            let is_outcome = |target: &Expr| matches!(target.kind, ExprKind::Local(id) | ExprKind::Narrowed(id) if id == *outcome);
            let first = cmp_outcome_member_check(program, core, left, is_outcome);
            let second = cmp_outcome_member_check(program, core, right, is_outcome);
            let expected_order = if op == BinaryOperator::LessEqual {
                "less"
            } else {
                "greater"
            };
            matches!(
                (first, second),
                (Some(a), Some("equivalent")) if a == expected_order
            ) || matches!(
                (first, second),
                (Some("equivalent"), Some(b)) if b == expected_order
            )
        }
        (
            BinaryOperator::NotEqual,
            [
                Stmt::Return {
                    value: Some(expr), ..
                },
            ],
        ) => {
            if let Some((UnaryOperator::Not, operand)) = expr.kind.unary()
                && matches!(expr.kind, ExprKind::Unary { .. })
                && is_forwarded_comparison_call(
                    program,
                    core,
                    declaration,
                    signature,
                    operand,
                    (lhs, rhs),
                    BinaryOperator::Equal,
                    true,
                    requirements,
                    visiting,
                )
            {
                return true;
            }
            is_forwarded_comparison_call(
                program,
                core,
                declaration,
                signature,
                expr,
                (lhs, rhs),
                BinaryOperator::NotEqual,
                true,
                requirements,
                visiting,
            )
        }
        _ => false,
    }
}

/// Unwrap Core's unexported `cmp_outcome_number(arg)` call.
fn cmp_outcome_number_arg<'a>(program: &Program, core: usize, expr: &'a Expr) -> Option<&'a Expr> {
    let owner = &program.modules[core];
    let ExprKind::Call {
        callee:
            Callee::Function {
                module,
                declaration,
                ..
            },
        form: Form::Named,
        arguments,
        ..
    } = &expr.kind
    else {
        return None;
    };
    if *module != core {
        return None;
    }
    let [arg] = arguments.as_slice() else {
        return None;
    };
    let declared = owner.declarations.get(*declaration)?;
    (declared.kind == crate::DeclarationKind::NativeFunction(Role::Value)
        && declared.name == "cmp_outcome_number")
        .then_some(&arg.value)
}

/// Match `cmp_outcome_number(CmpResult.<member>)` and return `<member>`.
fn cmp_result_member_name<'a>(program: &'a Program, core: usize, expr: &Expr) -> Option<&'a str> {
    let arg = cmp_outcome_number_arg(program, core, expr)?;
    let ExprKind::EnumMember {
        module,
        declaration,
        member,
    } = &arg.kind
    else {
        return None;
    };
    if *module != core {
        return None;
    }
    let owner = &program.modules[core];
    if owner
        .declarations
        .get(*declaration)
        .is_none_or(|decl| decl.name != "CmpResult")
    {
        return None;
    }
    let Some(Detail::Enum(enum_ty)) = owner.details.get(*declaration) else {
        return None;
    };
    enum_ty
        .members
        .get(*member)
        .map(|entry| entry.name.as_str())
}

/// Match `target == cmp_outcome_number(CmpResult.<member>)` (in either order)
/// using Core's native `eq_` on `i64`.
fn cmp_outcome_member_check<'a>(
    program: &'a Program,
    core: usize,
    expr: &Expr,
    mut is_target: impl FnMut(&Expr) -> bool,
) -> Option<&'a str> {
    let owner = &program.modules[core];
    let ExprKind::Call {
        callee:
            Callee::Candidate {
                module,
                declaration,
                requirements,
                ..
            },
        form: Form::Binary(BinaryOperator::Equal),
        arguments,
        ..
    } = &expr.kind
    else {
        return None;
    };
    let [left, right] = arguments.as_slice() else {
        return None;
    };
    if *module != core
        || !requirements.is_empty()
        || !exact_comparison_omitted_defaults(program, core, *declaration, &[])
        || !owner.declarations.get(*declaration).is_some_and(|decl| {
            matches!(
                decl.kind,
                crate::DeclarationKind::NativeCandidate(Role::Value, Some(op))
                    if op.module == core
                        && owner
                            .declarations
                            .get(op.declaration)
                            .is_some_and(|op_decl| op_decl.name == "eq_")
            )
        })
    {
        return None;
    }
    if is_target(&left.value) {
        cmp_result_member_name(program, core, &right.value)
    } else if is_target(&right.value) {
        cmp_result_member_name(program, core, &left.value)
    } else {
        None
    }
}

/// Match `cmp_outcome_number(compare_(lhs, rhs))` calling Core's native `compare_`.
fn is_cmp_outcome_of_compare(
    program: &Program,
    core: usize,
    expr: &Expr,
    lhs: usize,
    rhs: usize,
    requirements: &[Answer],
    visiting: &mut Vec<usize>,
) -> bool {
    let Some(compare_expr) = cmp_outcome_number_arg(program, core, expr) else {
        return false;
    };
    let ExprKind::Call {
        callee, arguments, ..
    } = &compare_expr.kind
    else {
        return false;
    };
    let Some((callee_decl, callee_reqs)) =
        resolve_inner_callee(program, core, callee, requirements, "compare_")
    else {
        return false;
    };
    let owner = &program.modules[core];
    if !owner.declarations.get(callee_decl).is_some_and(|decl| {
        matches!(
            decl.kind,
            crate::DeclarationKind::NativeCandidate(Role::Value, Some(op))
                if op.module == core
                    && owner
                        .declarations
                        .get(op.declaration)
                        .is_some_and(|op_decl| op_decl.name == "compare_")
        )
    }) || !callee_reqs.iter().all(|answer| {
        matches!(
            answer,
            Answer::Candidate {
                module,
                declaration,
                requirements,
                ..
            } if is_builtin_candidate(program, *module, *declaration, requirements, None, &[], visiting)
        )
    }) {
        return false;
    }
    let Some(Detail::Callable(inner_sig)) = owner.details.get(callee_decl) else {
        return false;
    };
    let Some((inner_lhs, inner_rhs)) = comparison_operand_slots(inner_sig) else {
        return false;
    };
    let [first, second] = arguments.as_slice() else {
        return false;
    };
    first.parameter == Some(inner_lhs)
        && second.parameter == Some(inner_rhs)
        && matches!(first.value.kind, ExprKind::Local(id) | ExprKind::Narrowed(id) if id == lhs)
        && matches!(second.value.kind, ExprKind::Local(id) | ExprKind::Narrowed(id) if id == rhs)
}

/// Match a forwarding call `eq_(lhs, rhs, ...)` or `ne_(rhs, lhs, ...)`
/// whose forwarded and omitted defaults stay exact and whose target stays builtin.
#[allow(clippy::too_many_arguments)]
fn is_forwarded_comparison_call(
    program: &Program,
    core: usize,
    outer_declaration: usize,
    outer_signature: &Signature,
    expr: &Expr,
    (lhs, rhs): (usize, usize),
    inner_op: BinaryOperator,
    allow_swap: bool,
    requirements: &[Answer],
    visiting: &mut Vec<usize>,
) -> bool {
    let ExprKind::Call {
        callee, arguments, ..
    } = &expr.kind
    else {
        return false;
    };
    let Some((callee_decl, callee_reqs)) =
        resolve_inner_callee(program, core, callee, requirements, inner_op.identity())
    else {
        return false;
    };
    let owner = &program.modules[core];
    let Some(Detail::Callable(inner_sig)) = owner.details.get(callee_decl) else {
        return false;
    };
    let Some((inner_lhs, inner_rhs)) = comparison_operand_slots(inner_sig) else {
        return false;
    };
    let mut given_lhs = None;
    let mut given_rhs = None;
    let mut supplied_slots = Vec::new();
    for argument in arguments {
        let Some(slot) = argument.parameter else {
            return false;
        };
        let (ExprKind::Local(local) | ExprKind::Narrowed(local)) = argument.value.kind else {
            return false;
        };
        if slot == inner_lhs {
            if given_lhs.replace(local).is_some() {
                return false;
            }
        } else if slot == inner_rhs {
            if given_rhs.replace(local).is_some() {
                return false;
            }
        } else {
            let Some(outer_param) = outer_signature.parameters.get(local) else {
                return false;
            };
            let Some(inner_param) = inner_sig.parameters.get(slot) else {
                return false;
            };
            if outer_param.name != inner_param.name
                || !exact_comparison_default(program, core, outer_declaration, local)
                || supplied_slots.contains(&slot)
            {
                return false;
            }
            supplied_slots.push(slot);
        }
    }
    let valid_operands = matches!(
        (given_lhs, given_rhs),
        (Some(a), Some(b)) if (a == lhs && b == rhs) || (allow_swap && a == rhs && b == lhs)
    );
    valid_operands
        && is_builtin_candidate(
            program,
            core,
            callee_decl,
            callee_reqs,
            Some(inner_op),
            &supplied_slots,
            visiting,
        )
}

/// Encode a normalized const input within the specialization key budget.
pub(crate) fn input_key(value: &Expr) -> Result<String, ConstInputFault> {
    let mut key = String::new();
    key_value(value, &mut key)?;
    // Strings spend their text budget during the read, before key framing.
    if key.len() > INPUT_BUDGET && !matches!(value.kind, ExprKind::Literal(Value::Str(_))) {
        return Err(ConstInputFault::ReaderLimit);
    }
    Ok(key)
}

/// Write keys from normalized values. Brackets frame lists, tuples and named
/// structures without repeatedly escaping a nested part's text. A dictionary
/// keeps the last value for each encoded key, then sorts and length-frames its
/// entries, making their boundaries and order independent of the source.
pub(crate) fn key_value(value: &Expr, output: &mut String) -> Result<(), ConstInputFault> {
    use ConstInputFault::Unread;
    use std::fmt::Write;

    let parts = match &value.kind {
        // TYPE-8: identical contents under different box types are distinct.
        ExprKind::Widen(payload) if value.ty.is_any_box() => {
            let ty = payload.ty.identity().ok_or(Unread)?;
            let _ = write!(output, "box:{}:{ty}:", ty.len());
            return key_value(payload, output);
        }
        ExprKind::Literal(Value::Str(text)) => {
            let _ = write!(output, "str:{}:", text.len());
            output.push_str(text);
            return Ok(());
        }
        ExprKind::Literal(Value::Float(value)) => {
            let _ = write!(output, "f64:{:016x}", value.to_bits());
            return Ok(());
        }
        ExprKind::Literal(value) => {
            output.push_str(&ConstantValue::from(value.clone()).key().ok_or(Unread)?);
            return Ok(());
        }
        ExprKind::EnumMember {
            module,
            declaration,
            member,
        } => {
            let _ = write!(output, "enum({module},{declaration},{member})");
            return Ok(());
        }
        ExprKind::Tuple(parts) => {
            output.push_str("tuple[");
            parts
        }
        // EXPR-9: a set used as a key has the same members regardless
        // of the order or multiplicity of the entries that supplied it.
        ExprKind::Sequence(parts) if matches!(value.ty, Type::Set(_)) => {
            let mut members = BTreeSet::new();
            for part in parts {
                let mut member = String::new();
                key_value(part, &mut member)?;
                members.insert(member);
            }
            output.push_str("set[");
            for member in members {
                let _ = write!(output, "{}:{member}", member.len());
            }
            output.push(']');
            return Ok(());
        }
        ExprKind::Sequence(parts) => {
            output.push_str("list[");
            parts
        }
        ExprKind::Pairs(entries) if matches!(value.ty, Type::Dict { .. }) => {
            let mut normalized = BTreeMap::new();
            for (key, value) in entries {
                let mut key_text = String::new();
                key_value(key, &mut key_text)?;
                let mut value_text = String::new();
                key_value(value, &mut value_text)?;
                normalized.insert(key_text, value_text);
            }
            output.push_str("dict[");
            for (key, value) in normalized {
                let length = key.len() + 1 + value.len();
                let _ = write!(output, "{length}:{key}:{value}");
            }
            output.push(']');
            return Ok(());
        }
        ExprKind::Construct {
            module,
            declaration,
            arguments,
            ..
        } => {
            // TYPE-1, GEN-2: descendants of one abstract key type can
            // instantiate the same declaration with different arguments.
            let ty = crate::constant::non_null(&value.ty);
            if !matches!(ty, Type::Named { module: m, declaration: d, .. }
                if m == module && d == declaration)
            {
                return Err(Unread);
            }
            let identity = ty.identity().ok_or(Unread)?;
            let _ = write!(output, "struct:{}:{identity}[", identity.len());
            for argument in arguments {
                key_value(&argument.value, output)?;
                output.push(',');
            }
            output.push(']');
            return Ok(());
        }
        _ => return Err(Unread),
    };
    for part in parts {
        key_value(part, output)?;
        output.push(',');
    }
    output.push(']');
    Ok(())
}

#[cfg(test)]
mod tests {
    use crate::tests::analyse_files;
    use hgl_diagnostics::Diagnostics;
    use hgl_source::SourceMap;

    use super::*;

    /// FN-8, UNIT-7: a fixed call must supply each parameter slot once.
    #[test]
    fn fixed_arguments_require_distinct_unpacked_slots() {
        let mut sources = SourceMap::new();
        let mut diagnostics = Diagnostics::new();
        let file = sources
            .add("m.hgl", "module m\nconst V: i64 = 1\n")
            .unwrap();
        let program = analyse_files(&sources, &[file], &mut diagnostics);
        assert!(!diagnostics.has_errors(), "{diagnostics:?}");
        let unit = &program.modules[0];
        let constant = unit.constants[unit.scope["V"][0]].as_ref().unwrap();
        let argument = |parameter, pack| Argument {
            parameter,
            pack,
            value: constant.value.clone(),
        };
        let bind = |first| {
            Reader::new(&program).bind_arguments(
                &[first, argument(Some(0), None)],
                INPUT_DEPTH,
                &[],
            )
        };
        assert!(bind(argument(Some(1), None)).is_ok());
        for invalid in [
            argument(None, None),
            argument(Some(0), None),
            argument(Some(2), None),
            argument(Some(1), Some(crate::hir::PackKey::Position(0))),
        ] {
            assert_eq!(bind(invalid), Err(ConstInputFault::Unread));
        }
    }

    /// UNIT-13's bounded helper reads have the same support boundary on
    /// every check; another check must not have prepaid their proof work.
    #[test]
    fn module_helper_read_budgets_do_not_depend_on_previous_checks() {
        let mut sources = SourceMap::new();
        let mut diagnostics = Diagnostics::new();
        let file = sources.add("m.hgl", "module m\nconst fn pattern(s: str) -> str {\nlet text = s\nreturn text\n}\nconst P: str = pattern(\"{}\")\n").unwrap();
        let program = analyse_files(&sources, &[file], &mut diagnostics);
        assert!(!diagnostics.has_errors(), "{diagnostics:?}");
        let declaration = program.modules[0].scope["P"][0];
        let value = Expr {
            kind: ExprKind::Constant {
                module: 0,
                declaration,
            },
            at: program.modules[0].declarations[declaration].at,
            ty: Type::Scalar(Scalar::Str),
            category: ValueCategory::Value,
            widened: false,
        };
        let read = |budget| {
            let mut reader = Reader::new(&program);
            reader.steps_left = budget;
            let value = reader.read_input(&value, INPUT_DEPTH, &[]);
            (value, budget - reader.steps_left)
        };
        let (first, spent) = read(INPUT_BUDGET);
        assert!(
            matches!(first.unwrap().kind, ExprKind::Literal(Value::Str(ref text)) if text == "{}")
        );
        assert_eq!(read(INPUT_BUDGET).1, spent);
        for _ in 0..2 {
            assert_eq!(read(spent - 1).0, Err(ConstInputFault::ReaderLimit));
            assert!(read(spent).0.is_ok());
        }
    }

    /// Equal composite values have the same identity even when their named
    /// fields are given in a different order. Floating keys keep their bits.
    #[test]
    fn const_keys_compare_normalized_parts() {
        let mut sources = SourceMap::new();
        let mut diagnostics = Diagnostics::new();
        let file = sources
            .add(
                "m.hgl",
                r#"module m
struct Settings {
    part: tuple<str, f64>
    count: i64
}
const A: Settings = Settings(part: ("a", 0.0), count: 1)
const B: Settings = Settings(count: 1, part: ("a", 0.0))
const C: Settings = Settings(part: ("a", -0.0), count: 1)
"#,
            )
            .unwrap();
        let program = analyse_files(&sources, &[file], &mut diagnostics);
        assert!(!diagnostics.has_errors(), "{diagnostics:?}");
        let key = |name: &str| {
            let module = &program.modules[0];
            let declaration = module.scope[name][0];
            let constant = module.constants[declaration].as_ref().unwrap();
            let mut reader = Reader::new(&program);
            let value = reader.read(&constant.value, INPUT_DEPTH, &[]).unwrap();
            let mut output = String::new();
            key_value(&value, &mut output).unwrap();
            output
        };
        assert_eq!(key("A"), key("B"));
        assert_ne!(key("A"), key("C"));
    }

    /// GEN-13 and EXPR-9: dictionary instance keys separate each key from
    /// its value, keep only the last write and ignore distinct-entry order (#761).
    #[test]
    fn const_dictionary_keys_delimit_entries_and_ignore_pair_order() {
        let mut sources = SourceMap::new();
        let mut diagnostics = Diagnostics::new();
        let file = sources
            .add(
                "m.hgl",
                r#"module m
const A: dict<i64, i64> = {1: 23, 12: 34}
const B: dict<i64, i64> = {12: 3, 1: 234}
const C: dict<i64, i64> = {1: 2, 3: 4}
const D: dict<i64, i64> = {3: 4, 1: 2}
"#,
            )
            .unwrap();
        let program = analyse_files(&sources, &[file], &mut diagnostics);
        assert!(!diagnostics.has_errors(), "{diagnostics:?}");
        let key = |name: &str| {
            let module = &program.modules[0];
            let declaration = module.scope[name][0];
            let constant = module.constants[declaration].as_ref().unwrap();
            let mut reader = Reader::new(&program);
            let value = reader.read(&constant.value, INPUT_DEPTH, &[]).unwrap();
            let mut output = String::new();
            key_value(&value, &mut output).unwrap();
            output
        };
        assert_ne!(key("A"), key("B"));
        assert_eq!(key("C"), key("D"));

        let at = program.modules[0].declarations[0].at;
        let integer = |number| Expr {
            kind: ExprKind::Literal(Value::Int(number)),
            at,
            ty: Type::Scalar(Scalar::I64),
            category: ValueCategory::Value,
            widened: false,
        };
        // EXPR-9: a set that is itself a key compares by membership.
        let set_key = |items: &[i64]| {
            let set = Expr::unsettled(
                ExprKind::Sequence(items.iter().map(|&item| integer(item)).collect()),
                Type::Set(Box::new(Type::Scalar(Scalar::I64))),
                at,
            );
            let mut text = String::new();
            key_value(&set, &mut text).unwrap();
            text
        };
        assert_eq!(set_key(&[2, 1, 2]), set_key(&[1, 2]));
        assert_ne!(set_key(&[2, 1]), set_key(&[1]));
        let dictionary_type = Type::Dict {
            key: Box::new(Type::Scalar(Scalar::I64)),
            value: Box::new(Type::Scalar(Scalar::I64)),
        };
        let dictionary = |entries: &[(i64, i64)]| Expr {
            kind: ExprKind::Pairs(
                entries
                    .iter()
                    .map(|&(key, value)| (integer(key), integer(value)))
                    .collect(),
            ),
            at,
            ty: dictionary_type.clone(),
            category: ValueCategory::Value,
            widened: false,
        };
        let key_of = |value: &Expr| {
            let mut output = String::new();
            key_value(value, &mut output).unwrap();
            output
        };
        let overwritten = dictionary(&[(1, 2), (1, 3)]);
        let opposite = dictionary(&[(1, 3), (1, 2)]);
        assert_ne!(key_of(&overwritten), key_of(&opposite));
        assert_eq!(key_of(&overwritten), key_of(&dictionary(&[(1, 3)])));

        let overwritten = dictionary(&[(1, 2), (1, 3), (3, 4)]);
        let normalized = dictionary(&[(3, 4), (1, 3)]);
        let pattern = Expr {
            kind: ExprKind::Literal(Value::Str("{}".to_owned())),
            at,
            ty: Type::Scalar(Scalar::Str),
            category: ValueCategory::Value,
            widened: false,
        };
        let outer = Expr {
            kind: ExprKind::Pairs(vec![(overwritten, pattern)]),
            at,
            ty: Type::Dict {
                key: Box::new(dictionary_type),
                value: Box::new(Type::Scalar(Scalar::Str)),
            },
            category: ValueCategory::Value,
            widened: false,
        };
        let found = Reader::new(&program)
            .dictionary_entry(&outer, &normalized, INPUT_DEPTH, &[])
            .unwrap();
        assert!(matches!(found.kind, ExprKind::Literal(Value::Str(text)) if text == "{}"));
    }

    /// OPS-12: Core comparison defaults count as built-in only when every
    /// required candidate in their chain also stays inside Core.
    #[test]
    fn core_comparison_defaults_require_core_answers() {
        let mut sources = SourceMap::new();
        let mut diagnostics = Diagnostics::new();
        let mut files: Vec<_> = crate::CORE_FILES
            .iter()
            .map(|&(name, text)| sources.add(name, text).unwrap())
            .collect();
        let file = sources
            .add(
                "m.hgl",
                r#"module m
struct Box {
    value: i64
}
impl const fn compare_(lhs: Box, rhs: Box) -> CmpResult => .equivalent
const OK: bool = 1.0 == 1
"#,
            )
            .unwrap();
        files.push(file);
        let program = analyse_files(&sources, &files, &mut diagnostics);
        assert!(!diagnostics.has_errors(), "{diagnostics:?}");

        let core = program.core().expect("core module");
        let user_module = program
            .modules
            .iter()
            .position(|module| module.path == "m")
            .expect("user module");
        let eq_op = program.modules[core].scope["eq_"][0];
        let eq_impl = program.modules[core]
            .declarations
            .iter()
            .position(|decl| {
                matches!(
                    decl.kind,
                    crate::DeclarationKind::Implementation(Role::Value, Some(op))
                        if op.module == core && op.declaration == eq_op
                )
            })
            .expect("core eq_ implementation");
        let add_op = program.modules[core].scope["add_"][0];
        let add_impl = program.modules[core]
            .declarations
            .iter()
            .position(|decl| {
                matches!(
                    decl.kind,
                    crate::DeclarationKind::Implementation(Role::Value, Some(op))
                        if op.module == core && op.declaration == add_op
                )
            })
            .expect("core add_ implementation");
        let compare_op = program.modules[core].scope["compare_"][0];
        let core_compare = program.modules[core]
            .declarations
            .iter()
            .position(|decl| {
                matches!(
                    decl.kind,
                    crate::DeclarationKind::NativeCandidate(Role::Value, Some(op))
                        if op.module == core && op.declaration == compare_op
                )
            })
            .expect("core native compare_");
        let user_compare = program.modules[user_module]
            .declarations
            .iter()
            .position(|decl| {
                matches!(
                    decl.kind,
                    crate::DeclarationKind::Implementation(Role::Value, Some(op))
                        if op.module == core && op.declaration == compare_op
                )
            })
            .expect("user compare_");

        let core_answer = Answer::Candidate {
            operator: (core, compare_op),
            module: core,
            declaration: core_compare,
            generics: Vec::new(),
            type_packs: Vec::new(),
            defaulted: Vec::new(),
            operator_defaulted: Box::default(),
            requirements: Vec::new(),
        };
        let user_answer = Answer::Candidate {
            operator: (core, compare_op),
            module: user_module,
            declaration: user_compare,
            generics: Vec::new(),
            type_packs: Vec::new(),
            defaulted: Vec::new(),
            operator_defaulted: Box::default(),
            requirements: Vec::new(),
        };

        assert!(is_builtin_candidate(
            &program,
            core,
            eq_impl,
            &[core_answer],
            Some(BinaryOperator::Equal),
            &[],
            &mut Vec::new(),
        ));
        assert!(!is_builtin_candidate(
            &program,
            core,
            eq_impl,
            &[user_answer],
            Some(BinaryOperator::Equal),
            &[],
            &mut Vec::new(),
        ));
        assert!(!is_builtin_candidate(
            &program,
            core,
            eq_impl,
            &[Answer::Stated(0)],
            Some(BinaryOperator::Equal),
            &[],
            &mut Vec::new(),
        ));
        assert!(!is_builtin_candidate(
            &program,
            core,
            eq_impl,
            &[Answer::Unread],
            Some(BinaryOperator::Equal),
            &[],
            &mut Vec::new(),
        ));
        assert!(!is_builtin_candidate(
            &program,
            core,
            add_impl,
            &[],
            None,
            &[],
            &mut Vec::new(),
        ));

        let foreign_call = Expr {
            kind: ExprKind::Call {
                callee: Callee::Function {
                    module: user_module,
                    declaration: program.modules[core].declarations.len() + 10,
                    generics: Vec::new(),
                    type_packs: Vec::new(),
                    defaulted: Vec::new(),
                    requirements: Vec::new(),
                    defer_pack_members: false,
                    contextual: Vec::new(),
                    test_candidates: None,
                    options: None,
                },
                arguments: vec![Argument {
                    parameter: Some(0),
                    pack: None,
                    value: Expr {
                        kind: ExprKind::Literal(Value::Int(0)),
                        at: program.modules[user_module].declarations[0].at,
                        ty: Type::Scalar(Scalar::I64),
                        category: ValueCategory::Value,
                        widened: false,
                    },
                }],
                form: Form::Named,
                text: None,
                braced: Vec::new(),
                lifted: false,
            },
            at: program.modules[user_module].declarations[0].at,
            ty: Type::Scalar(Scalar::I64),
            category: ValueCategory::Value,
            widened: false,
        };
        assert!(cmp_outcome_number_arg(&program, core, &foreign_call).is_none());
    }
}
