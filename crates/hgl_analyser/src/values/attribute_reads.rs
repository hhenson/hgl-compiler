//! `getattr_(x, name)` written with a constant name: the member read
//! `x.name` (GEN-19), the name of a field loop's pass among those
//! constants (CTRL-15). And `getitem_(x, k)` of a list, a dictionary or a
//! tuple: the index read `x[k]` (GEN-19d, GEN-19e). Part of the typing
//! pass ([`super`]); the member or the element itself is read as
//! [`super::members`] reads `x.name` or `x[k]`. Deferred operators
//! are replayed here once their arguments settle (FN-3, GEN-7).

use super::Written;
use crate::body::TokenSite;
use crate::near_names::among_members;
use crate::values::operands::SourceOperands;

use super::Typer;
use super::endpoints::EndpointShapes;
use super::fit::whole;
use super::forms::{index_collection, read_source};
use super::held::held_type;
use super::member_calls::MemberName;
use super::modes::Modes;
use super::operands::Read;
use super::operators::{OperatorRead, ReplayedCall};
use super::places::owner_shape;
use crate::body::terms::CoreName;
use crate::declared::{agree, same_type, substitute_within};
use crate::hir::{
    self, Callee, DeferredOperator, Expr, ExprKind, Form, Local, Stmt, ValueCategory,
};
use crate::program::LocalKind;
use crate::types::{Argument, CallArguments, Constant, ConstantValue, Signature, Type};
use crate::{codes, error};
use hgl_diagnostics::{Category, Location};

impl<'a> Typer<'a> {
    /// GEN-5 and GEN-7: reapply named selection to the original written
    /// call with the types and categories of its settled arguments.
    pub(super) fn settle_operator(&mut self, call: &Expr) -> Option<(ExprKind, Type)> {
        let ExprKind::Call {
            callee: Callee::DeferredOperator(deferred),
            arguments,
            form,
            ..
        } = &call.kind
        else {
            return None;
        };
        let ready = arguments
            .iter()
            .zip(&deferred.contextual)
            .all(|(argument, contextual)| {
                if *contextual {
                    // GEN-2e: a constructor is ready once only the candidate
                    // can say more of it, as in `Box(value: (chosen, .buy))`.
                    !self.contextual_operator_argument_pending(&argument.value, true)
                        && !self.still_settles(&argument.value)
                } else {
                    whole(&argument.value.ty)
                        && self.category(&argument.value) != ValueCategory::Unsettled
                }
            });
        if !ready {
            return None;
        }
        if *form != Form::Named {
            let node = self.retained_operand(Read::Logic, deferred.list)?.retain();
            return self.settle_logic(*form, deferred.identity, &node, arguments);
        }
        // EXPR-2: a deferred named call records the list, even for ().
        let application = self
            .retained_operand(Read::Operator, deferred.list)?
            .retain();
        // GEN-7, GEN-14: an undecided run that has no constructor arm has no
        // separate unqualified name for replay.
        let list = application.construction();
        if !deferred.captured
            && matches!(list.term(), crate::body::Term::Select { .. })
            && !list.qualified()
        {
            return None;
        }
        let callable = if deferred.captured {
            Some(super::operands::arguments_of(&list).into_iter().next()?.1)
        } else {
            None
        };
        let named = callable
            .clone()
            .or_else(|| list.callee())
            .unwrap_or_else(|| list.clone());
        let name = named.name()?;
        let map: Vec<_> = self
            .env
            .instance()
            .iter()
            .map(|(at, argument)| (*at, argument))
            .collect();
        let expected = deferred
            .expected
            .as_ref()
            .map(|ty| substitute_within(ty, &map));
        let written = deferred.generics.as_ref().map(|given| CallArguments {
            at: given.at,
            arguments: given
                .arguments
                .iter()
                .map(|(at, argument)| (*at, crate::instance::placed(argument, &map)))
                .collect(),
            declined: given.declined.clone(),
        });
        // IDX-1, IDX-6, GEN-19b/d/e: the settled owner can make
        // this call a member or index read before candidate selection.
        if callable.is_none()
            && let Some(read) =
                self.settled_projection(deferred, list.view(), &name, written.as_ref(), arguments)
        {
            return Some(read);
        }
        self.index_instance_locals();
        let captured = callable.as_ref().map(|node| node.site());
        let lifted = deferred.lifted.then(|| list.at());
        let selected = self.with_position(Modes::CALLABLE, captured, |typer| {
            typer.with_position(Modes::LIFTED_CALL, lifted, |typer| {
                typer.call_operator_with(
                    &name,
                    &list,
                    deferred.identity,
                    expected.as_ref(),
                    written.as_ref(),
                    OperatorRead::Replay(ReplayedCall {
                        arguments,
                        contextual: &deferred.contextual,
                        source_expected: deferred.expected.as_ref(),
                    }),
                )
            })
        });
        Some(selected)
    }

    /// GEN-19: "`getattr_(x, name)` written with a name that is a
    /// constant (CTRL-15) is the read `x.name` and binds as that read
    /// does." The call names core's `getattr_` with its two arguments, and
    /// the name is a `str` constant: a literal, a constant, the name a
    /// field loop's pass binds, or a generic value parameter (GEN-8c),
    /// whose value each instance reads. `generics` is the generic
    /// arguments the call writes, when it writes them (GEN-8).
    ///
    /// `None` leaves the call to the operator's candidates (GEN-5): a name
    /// that is not a constant, and a value whose type has no member the
    /// language reads, which a program's own candidate can serve.
    pub(super) fn constant_member_read(
        &mut self,
        call: Written<'a>,
        callee: &TokenSite,
        found: (usize, &[usize]),
        generics: Option<&CallArguments>,
        expected: Option<&Type>,
    ) -> Option<(ExprKind, Type)> {
        let public = self.projection_operator(CoreName::GetAttr, found)?;
        let (value, name) = self.projection_inputs(call, public)?;
        let at = name.at();
        if let Some(read) = self.member_name(name) {
            // The value is read once to learn its type. The read is
            // taken back when the language has no member of it to read.
            let mark = self.mark();
            // TYPE-5, GEN-8: a written schema decides whether braces
            // construct the owner or form a dictionary.
            let types = self.written_types(call, callee, public, generics);
            let hint = types.as_ref().and_then(|[owner, _]| owner.as_ref());
            let base = self.projection_base_with_hint(value, hint);
            // ERR-3, GEN-7: a tag test already identifies a result
            // payload even while the binding's type is unknown. Let
            // DeferredMember keep the fact and check its category later.
            let guarded = matches!(&read, MemberName::Field(field)
                if base.ty.is_untold() && self.payload_proven(&base, field));
            let unsettled = self.modes.graph()
                && base.ty.is_untold()
                && !matches!(base.kind, ExprKind::Unread)
                && generics.is_none()
                && matches!(&read, MemberName::Field(_));
            // GEN-19b, TIME-9: a constant selector naming a dependent
            // endpoint follows the same child path as a dot.
            let endpoint = self.modes.naming().is_some()
                && matches!(read, MemberName::Field(_))
                && (matches!(base.ty, Type::Parameter { .. } | Type::PackMember { .. })
                    || super::children::dependent_projection(&base));
            if !guarded
                && !endpoint
                && !unsettled
                // GEN-7, TIME-9: a hook's child of a pack entry waits for the
                // entry's type, as the dot form does.
                && self.deferred_pack_selection(&base).is_none()
                && !language_member(&base.ty, &read)
                && !self.generic_struct(owner_shape(&base.ty), &read)
            {
                self.take_back(mark, false);
                // GEN-7e: an instance selects as the use written with its
                // own types does, and there the type can be one the
                // language reads members of.
                if instance_type(&base.ty) {
                    self.results.defer_field_loop();
                }
                return None;
            }
            return Some(self.projected_member(call, base, name, read, types, expected));
        }
        // CTRL-15, GEN-7: in a generic body the loop's passes are composed
        // only in each instance, which reads the name as its constant. Here
        // the read of the value looped over is that pass's field value.
        let (field, selector) = self.loop_field_selector(name)?;
        let (over, item) = (field.over.clone(), field.ty());
        let base = self.expression_use(value, None);
        // GEN-8: each instance holds the second to its pass's field.
        let written = self.written_types(call, callee, public, generics);
        if !written.is_some_and(|[owner, _]| {
            let field = MemberName::Instance(ConstantValue::Unknown);
            self.owner_as_written(&base, owner.as_ref(), &field, at)
        }) {
            return Some((ExprKind::Unread, Type::Unknown));
        }
        // GEN-19b, EXPR-7: the layout identifies the field, but the
        // receiver of this read determines how that field is published.
        let (layout, atomic) = self.iteration_layout(&base);
        let ty = if *layout == over {
            self.membership_type(if atomic { Type::atomic(item) } else { item })
        } else {
            Type::Unknown
        };
        let (kind, _) = self.awaited_member(base, name, selector);
        Some((kind, ty))
    }

    /// IDX-1, GEN-7/8: apply the same owner and result checks at
    /// the written read and when a graph discovers a struct later.
    fn projected_member(
        &mut self,
        call: Written<'_>,
        base: Expr,
        name: Written<'_>,
        read: MemberName,
        types: Option<[Option<Type>; 2]>,
        expected: Option<&Type>,
    ) -> (ExprKind, Type) {
        let at = name.at();
        // GEN-7: each instance reads the body again, where the name is
        // its value. The read of a generic struct's field is left to the
        // instances by `member_of`.
        if matches!(read, MemberName::Instance(_)) {
            self.results.defer_field_loop();
        }
        let Some([owner, field_type]) = types else {
            return (ExprKind::Unread, Type::Unknown);
        };
        if !self.owner_as_written(&base, owner.as_ref(), &read, at) {
            return (ExprKind::Unread, Type::Unknown);
        }
        let field = match read {
            MemberName::Field(field) => field,
            MemberName::Instance(selector) => return self.awaited_member(base, name, selector),
        };
        let origin = Some((call.owner, call.used));
        let (kind, ty) = self.member_of(base, &field, at, origin, expected);
        // GEN-8: V is the type of the field. The read stays as the dot
        // gives it, for its own checks in a hook (TIME-1, FN-16).
        self.written_result(field_type, kind, ty, call.at())
    }

    /// IDX-3, IDX-6, GEN-19d condition 1, GEN-19e condition 5: `getitem_(x, k)` of a list,
    /// a dictionary or a tuple, or of the `T?` or the `result` of one, "binds
    /// as `x[k]` does", whatever candidates are declared. `None` leaves the
    /// call to the operator's candidates (GEN-5): a container of another
    /// type, and one whose type is known only later
    /// ([`Typer::settled_projection`]).
    pub(super) fn written_index_read(
        &mut self,
        call: Written<'a>,
        callee: &TokenSite,
        named: (usize, &[usize]),
        generics: Option<&CallArguments>,
    ) -> Option<(ExprKind, Type)> {
        let (public, container, key) = self.projection_operands(call, CoreName::GetItem, named)?;
        // EXPR-9: a bracket literal can be a dictionary or a list of
        // pairs. Give it C before deciding which read the call denotes.
        let mark = self.mark();
        let types = self.written_types(call, callee, public, generics);
        let owner = types.as_ref().and_then(|[c, _, _]| c.as_ref());
        // EXPR-2: a key written first can assign a place the container
        // reads. Without C, probe for the key's context and undo the probe.
        let key_first = self.key_first(call, key);
        let (key, first) = if key_first && (owner.is_some() || self.may_reread()) {
            let probed;
            let ty = match owner {
                Some(ty) => ty,
                None => {
                    let trial = self.mark();
                    probed = self.projection_base(container).ty;
                    self.take_back(trial, false);
                    &probed
                }
            };
            let (value, source) = self.index_key(key, owner_shape(ty));
            (key.to(source), Some(value))
        } else {
            (key, None)
        };
        let base = self.projection_base_with_hint(container, owner);
        // GEN-19d, TIME-9: preserve brackets on a dependent child
        // when naming an endpoint. Its instance checks the actual key.
        let endpoint =
            self.modes.naming().is_some() && super::children::dependent_projection(&base);
        if !indexes(&base.ty) && !endpoint {
            self.take_back(mark, false);
            // GEN-7b, GEN-7e, GEN-19d: leave admission to the operator.
            // Each instance must classify the read again before selecting
            // a candidate, since its container can have built-in brackets.
            if instance_type(&base.ty) {
                self.defer_use(&call.retain(), crate::obligations::Entry::Select, call.at());
            }
            return None;
        }
        Some(self.projected_index(base, key, first, types, call.at(), key_first))
    }

    /// GEN-7, GEN-19b/d/e: classify a written projection again with
    /// its settled operands before looking for a program candidate.
    ///
    /// A key that takes its type from its place, `.buy` or `[]`, is read here
    /// as what the container's key is (EXPR-5, EXPR-9). Any other has been
    /// read, and is not read twice.
    pub(super) fn settled_projection(
        &mut self,
        deferred: &DeferredOperator,
        call: Written<'_>,
        callee: &TokenSite,
        generics: Option<&CallArguments>,
        arguments: &[hir::Argument],
    ) -> Option<(ExprKind, Type)> {
        let operator = deferred.identity;
        let named = [operator.declaration];
        // EXPR-1/2: typed operands can lose grouping. Arguments and
        // contextual flags both follow the written order, even with labels.
        let read = |node: Written<'_>| {
            let position = self
                .supplied(call)
                .position(|(_, arg)| arg.used == node.used)?;
            arguments
                .get(position)
                .zip(deferred.contextual.get(position))
        };
        let found = (operator.module, named.as_slice());
        if let Some((public, value, name)) =
            self.projection_operands(call, CoreName::GetAttr, found)
        {
            let member = self.member_name(name)?;
            let base = &read(value)?.0.value;
            if !language_member(&base.ty, &member) {
                return None;
            }
            let types = self.written_types(call, callee, public, generics);
            return Some(self.projected_member(call, base.clone(), name, member, types, None));
        }
        let (public, container, key) = self.projection_operands(call, CoreName::GetItem, found)?;
        let base = read(container)?.0.value.clone();
        if !indexes(&base.ty) {
            return None;
        }
        let (given, contextual) = read(key)?;
        let key_first = self.key_first(call, key);
        // GEN-2e: a constructor that has settled whole has been read.
        let placed = *contextual
            && self
                .settled_alone(&key.retain(), &given.value)
                .is_none_or(|ty| !whole(&ty));
        let (key, value) = if placed {
            self.index_instance_locals();
            (key, None)
        } else {
            // Retain the key's actual operand after EXPR-1 or CTRL-16.
            let source = self.fitted_operand(Some(key.site()), given.value.at)?;
            (source, Some(given.value.clone()))
        };
        let types = self.written_types(call, callee, public, generics);
        Some(self.projected_index(base, key, value, types, call.at(), key_first))
    }

    /// GEN-8, GEN-19d: check the types written for the language's read,
    /// including when the key has already been read in a graph instance.
    fn projected_index(
        &mut self,
        base: Expr,
        key: Written<'_>,
        value: Option<Expr>,
        types: Option<[Option<Type>; 3]>,
        at: Location,
        key_first: bool,
    ) -> (ExprKind, Type) {
        let unread = (ExprKind::Unread, Type::Unknown);
        let Some([container, index, result]) = types else {
            return unread;
        };
        if !self.check_index_types(&base, container.as_ref(), index.as_ref(), key.at()) {
            return unread;
        }
        let (kind, ty) = self.index_of(base, key, value, None);
        // GEN-7 D1, IDX-3: the tuple type can settle V before its
        // element fits. Defer only a comparison still undecided.
        let (kind, ty) = if self.modes.graph()
            && pending_tuple_entry(&kind)
            && result.as_ref().is_some_and(|v| same_type(v, &ty).is_none())
        {
            (kind, ty)
        } else {
            self.written_result(result, kind, ty, at)
        };
        if key_first {
            return self.hold_index(kind, ty, at);
        }
        (kind, ty)
    }

    /// EXPR-2: only reversed named arguments put a non-literal key first.
    fn key_first(&self, call: Written<'_>, key: Written<'_>) -> bool {
        self.supplied(call)
            .next()
            .is_some_and(|(_, first)| first.used.term == key.used.term)
            && !key.ungrouped().retain().literal()
    }

    /// EXPR-2: the bracket operation evaluates its base first. Bind an
    /// earlier key once before it, leaving a tuple's folded position and
    /// a temporal endpoint path intact for EXPR-7 and TIME-4.
    fn hold_index(&mut self, mut kind: ExprKind, ty: Type, at: Location) -> (ExprKind, Type) {
        let ExprKind::Index { base, index } = &mut kind else {
            return (kind, ty);
        };
        // GEN-21a, IDX-6: index_of has already folded proven positions.
        // A possibly overflowing negation still runs first (NUM-2).
        // TIME-9a.3: a hook loop over a collection with no whole value binds
        // its child directly, so keep a list path intact for structural views
        // (ordinary list indexing still evaluates `index_first`, EXPR-2).
        let shown_list = matches!(base.ty, Type::List { .. })
            && base.ty.has_abstract_endpoint(self.env.program)
            && base
                .place_root()
                .local_read()
                .is_some_and(|local| self.flow.locals()[local].kind == LocalKind::Iteration);
        if matches!(index.kind, ExprKind::Literal(_) | ExprKind::Constant { .. })
            || self.reads_children() && (self.input_of(base).is_some() || shown_list)
        {
            return (kind, ty);
        }
        let local = self.flow.declare_unnamed(Local {
            name: "index".to_owned(),
            at: index.at,
            kind: LocalKind::Let,
            ty: index.ty.clone(),
            category: self.category(index),
            holds: None,
        });
        let held = Expr::unsettled(ExprKind::Local(local), index.ty.clone(), index.at);
        let key = std::mem::replace(index.as_mut(), held);
        let read = Expr::unsettled(kind, ty.clone(), at);
        (
            ExprKind::Block {
                statements: vec![Stmt::Declare {
                    local,
                    value: Some(key),
                }],
                value: Some(Box::new(read)),
                returns: false,
            },
            ty,
        )
    }

    /// GEN-2b, TYPE-10/11: C is a parameter. Keep the actual extent
    /// and the window connection on the read for bounds and lifting.
    fn check_index_types(
        &mut self,
        base: &Expr,
        container: Option<&Type>,
        index: Option<&Type>,
        at: Location,
    ) -> bool {
        let shape = owner_shape(&base.ty);
        if let Some(written) = container
            && !self.admits(written, base.ty.omission_removed())
            && !self.admits(written, shape)
            && !super::fit::fixed_list_for_parameter(written, shape)
            && !self.lifted_window(written, true, base, super::slots::Takes::Parameters)
        {
            self.written_mismatch(written, &base.ty, base.at);
            return false;
        }
        super::members::index_operand(shape).is_none_or(|(expected, _)| {
            self.check_written(index, &expected.without_key_parts(), at)
        })
    }

    /// GEN-7/8: a member's phase or a tuple element's type can settle
    /// after operator selection. Check the written arguments independently
    /// of the destination of the read.
    pub(super) fn check_settled_projection(&mut self, value: &Expr) {
        let Some(call) = self.retained_operand(super::Read::Generics, value.at) else {
            return;
        };
        let Some(given) = self.env.call_of(call.owner, call.used) else {
            return;
        };
        let map: Vec<_> = self
            .env
            .instance()
            .iter()
            .map(|(at, arg)| (*at, arg))
            .collect();
        let mut types = given.arguments.iter().map(|(_, arg)| match arg {
            Argument::Type(ty) => Some(substitute_within(ty, &map)),
            _ => None,
        });
        // Both calls write C first and V last. Only getitem_ has K.
        let [owner, second, third] = std::array::from_fn(|_| types.next().flatten());
        let result = match &value.kind {
            ExprKind::Index { base, index } => {
                if !self.check_index_types(
                    original_operand(base),
                    owner.as_ref(),
                    second.as_ref(),
                    index.at,
                ) {
                    return;
                }
                third
            }
            // ERR-4/15: a result's success can itself be an error.
            ExprKind::Field { base, .. }
            | ExprKind::ErrorPart { base, .. }
            | ExprKind::Payload { result: base, .. } => {
                if let Some((_, name)) = self.member_call(call)
                    && !self.owner_as_written(
                        original_operand(base),
                        owner.as_ref(),
                        &name,
                        value.at,
                    )
                {
                    return;
                }
                second
            }
            _ => return,
        };
        self.check_written(result.as_ref(), value.ty.omission_removed(), value.at);
    }

    /// GEN-8: the written types of core's `getattr_<C, V>`, `slice<S, R>` or
    /// `getitem_<C, K, V>`, leaving omitted arguments to the read.
    pub(super) fn written_types<const N: usize>(
        &mut self,
        call: Written<'_>,
        callee: &TokenSite,
        public: &Signature,
        generics: Option<&CallArguments>,
    ) -> Option<[Option<Type>; N]> {
        let Some(given) = generics else {
            // Construct each empty slot separately because a Type is not Copy.
            return Some([const { None }; N]);
        };
        let given = self.explicit_generics(callee, public, &call.retain(), Some(given))?;
        if given.faulty {
            return None;
        }
        let mut types = given.fixed.into_iter().map(|argument| match argument {
            Some(Argument::Type(ty)) => Some(ty),
            _ => None,
        });
        Some(std::array::from_fn(|_| types.next().flatten()))
    }

    /// GEN-8, EXPR-5: whether what the member is read of is a value of the
    /// type `written` for it, which has the member too; reported where not.
    /// GEN-19e: a `T?`, a result and an `atomic<S>` are read as what they
    /// hold.
    fn owner_as_written(
        &mut self,
        base: &Expr,
        written: Option<&Type>,
        name: &MemberName,
        at: Location,
    ) -> bool {
        let Some(written) = written else {
            return true;
        };
        // IDX-2, ERR-3: value and error belong to the result itself.
        // TYPE-14: the optional input publishes its atomic without the ?.
        let published = base.ty.omission_removed();
        let read = if matches!(name, MemberName::Field(field) if matches!(field.as_str(), "value" | "error"))
            && matches!(published, Type::Result { .. })
        {
            published
        } else {
            owner_shape(published)
        };
        if !self.admits(written, published) && !self.admits(written, read) {
            self.written_mismatch(written, &base.ty, base.at);
            return false;
        }
        // TYPE-5: a struct given as one of its parents has the parent's
        // fields there.
        let shape = owner_shape(written);
        if let MemberName::Field(field) = name
            && matches!(shape, Type::Named { .. })
            && !agree(shape, read)
            && self.struct_member(read, name)
            && !self.struct_member(shape, name)
        {
            self.results.diagnostics.emit(
                error(
                    Category::Name,
                    codes::MEMBER_UNKNOWN,
                    at,
                    format!("`{shape}` has no field `{field}`"),
                    "EXPR-7",
                )
                .seeking(field, among_members(shape)),
            );
            return false;
        }
        true
    }

    /// True where the field read, of type `ty`, is of the type `written`
    /// for it: the field's own, or the one its value is read as (TYPE-9,
    /// TYPE-11). A result is not converted, so a V that a `V?` or an `f64`
    /// could take is another type.
    pub(super) fn is_written(&self, written: &Type, ty: &Type) -> bool {
        let held = held_type(self.env.program, ty);
        [ty, &held]
            .into_iter()
            .any(|ty| same_type(written, ty) != Some(false) && self.admits(written, ty))
    }

    /// GEN-8, TYPE-9/11, TIME-9: V describes the endpoint when it
    /// is named, and the held value when a hook reads its payload.
    fn written_result(
        &mut self,
        written: Option<Type>,
        kind: ExprKind,
        ty: Type,
        at: Location,
    ) -> (ExprKind, Type) {
        let Some(written) = written else {
            return (kind, ty);
        };
        let value = Expr::unsettled(kind, ty, at);
        let held;
        let read = if self.modes.hook().is_some() && !self.names_child(&value) {
            held = held_type(self.env.program, &value.ty);
            &held
        } else {
            value.ty.omission_removed()
        };
        if !self.check_written(Some(&written), read, at) {
            return (ExprKind::Unread, Type::Unknown);
        }
        (value.kind, value.ty)
    }

    /// GEN-8: neither a key nor a result is widened to fit its written type.
    fn check_written(&mut self, written: Option<&Type>, read: &Type, at: Location) -> bool {
        let Some(written) = written else {
            return true;
        };
        if same_type(written, read) != Some(false) && self.admits(written, read) {
            return true;
        }
        self.written_mismatch(written, read, at);
        false
    }

    /// Reports the type `written` for what is a `ty`, at `at`.
    pub(super) fn written_mismatch(&mut self, written: &Type, ty: &Type, at: Location) {
        self.results.diagnostics.emit(error(
            Category::Type,
            codes::TYPE_MISMATCH,
            at,
            format!("this is `{ty}`, and the generic argument written for it is `{written}`"),
            "EXPR-5",
        ));
    }

    /// GEN-8c, CTRL-14, GEN-19b: a graph keeps the base so the deferred
    /// projection has the same connection category as a direct read. Of a
    /// struct a hook reads the children of, the read keeps its base, so what
    /// holds of every child is judged where it is declared (TIME-5, FN-16). One of
    /// a pack entry waits for the entry's own type too (FN-19).
    fn awaited_member(
        &self,
        base: Expr,
        name: Written<'_>,
        selector: ConstantValue,
    ) -> (ExprKind, Type) {
        let at = name.at();
        let name = name.text().to_string();
        let member = Expr::unsettled(
            ExprKind::DeferredMember {
                base: Box::new(base),
                name: name.clone(),
                instance_name: Some(Constant {
                    text: name,
                    value: selector,
                }),
                at,
                expected: None,
                lifted_call: None,
                writing: false,
                variant_proven: false,
            },
            Type::Unknown,
            at,
        );
        let kind = if self.modes.graph()
            || self.modes.hook().is_some()
                && (self.input_of(&member).is_some()
                    || self.deferred_pack_selection(&member).is_some())
        {
            member.kind
        } else {
            ExprKind::Unread
        };
        (kind, Type::Unknown)
    }

    /// GEN-3, GEN-7: a generic parameter its requirement states is a
    /// struct, of either kind, or one of listed types that each have the
    /// member: a struct, or a scalar with properties (TYPE-2, TYPE-24). `getattr_(p, "x")` and `p.x`
    /// of one are read in each instance. A parameter with no such requirement
    /// keeps the operator's candidates its requirement may state.
    fn generic_struct(&self, ty: &Type, name: &MemberName) -> bool {
        if !matches!(ty, Type::Parameter { .. } | Type::PackMember { .. }) {
            return false;
        }
        if super::requirements::category_holds(
            self.env.program,
            ty,
            super::requirements::Categories::ANY_STRUCT,
        ) == Some(true)
        {
            return true;
        }
        let Type::Parameter { at, .. } = ty else {
            return false;
        };
        self.finite_domains()
            .memberships()
            .iter()
            .any(|(parameter, choices)| {
                parameter == at
                    && !choices.is_empty()
                    && choices.iter().all(|choice| {
                        matches!(choice, Argument::Type(ty)
                            if self.struct_member(ty, name) || scalar_member(ty, name))
                    })
            })
    }
}

/// GEN-7/8, EXPR-8: C gives a tuple literal its target types before
/// every element has settled. A dependent V still needs checking in
/// the instance. Tuple positions are normalised.
pub(super) fn pending_tuple_entry(kind: &ExprKind) -> bool {
    let ExprKind::Index { base, index } = kind else {
        return false;
    };
    let (ExprKind::Tuple(items), ExprKind::Literal(hir::Value::Int(position))) =
        (&super::lifting::block_tail(base).kind, &index.kind)
    else {
        return false;
    };
    usize::try_from(*position)
        .ok()
        .and_then(|position| items.get(position))
        .is_some_and(|entry| !super::fit::whole(&entry.ty))
}

/// ERR-12/15: a settled read can already carry the implicit reads
/// introduced by the projection. Its written owner constrains the operand
/// before those reads, just as it did at the original call.
fn original_operand(base: &Expr) -> &Expr {
    read_source(base).unwrap_or(base)
}

/// True when brackets of a value of `ty` are the language's own (GEN-19,
/// condition 7), through a `T?` or a result (GEN-19e) and of an
/// `atomic<S>` (GEN-19d: "structural or atomic").
fn indexes(ty: &Type) -> bool {
    index_collection(owner_shape(ty))
}

/// True when the language reads a member of a value of `ty` itself: a
/// struct's field among them, through a `T?` or a result (ERR-12,
/// ERR-15) and of an `atomic<S>` (TYPE-9).
fn language_member(ty: &Type, name: &MemberName) -> bool {
    match ty {
        Type::Nullable(inner) | Type::Atomic(inner) => language_member(inner, name),
        // ERR-3, GEN-19e: only value and error are the result's own.
        Type::Result { value, .. } => match name {
            MemberName::Field(field) if !matches!(field.as_str(), "value" | "error") => {
                language_member(value, name)
            }
            _ => true,
        },
        ty => super::members::has_members(ty),
    }
}

/// TYPE-2, TYPE-24: true when `ty` is a scalar with properties and `name` is
/// one of them, or one that only an instance names.
fn scalar_member(ty: &Type, name: &MemberName) -> bool {
    ty.scalar_properties().iter().any(|property| match name {
        MemberName::Field(name) => name == property.name(),
        MemberName::Instance(_) => true,
    })
}

/// GEN-7e: a wrapped parameter can gain members or brackets in an instance.
fn instance_type(ty: &Type) -> bool {
    matches!(
        owner_shape(ty),
        Type::Parameter { .. } | Type::PackMember { .. }
    )
}
