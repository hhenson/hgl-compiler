//! Lower paths in hooks from analysed expressions to borrowed steps for a
//! target (TIME-1, TIME-9, END-8). A read uses each expression's type. The
//! declaration follows the original types since a read can already have
//! unwrapped a payload (TYPE-9, TYPE-11).

use hgl_analyser::LayoutChecks;
use hgl_analyser::hir::{Expr, ExprKind, Local, LocalId, Raise, Value};
use hgl_analyser::{NamedKind, Program, Type};
use hgl_diagnostics::Location;

use crate::types::has_members;

/// Where a path starts, before checking a local's role (TIME-1, END-8).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Root {
    /// An ordinary or narrowed read, possibly an input or `out`.
    Local(LocalId),
    /// An endpoint already captured by a binding.
    Bound(LocalId),
}

/// The bound endpoint from which `value` descends, if any (END-8, FN-14).
pub fn bound_local(value: &Expr) -> Option<LocalId> {
    // ERR-12, TYPE-9: stay consistent with `path` so projections through
    // `PresentChild` or `NullRead` only resolve when the payload has members,
    // and a bare `NullRead` (like a bare `PresentChild`) is not a bound child.
    if matches!(value.kind, ExprKind::NullRead { .. }) {
        return None;
    }
    match path(value)?.root {
        Root::Bound(local) => Some(local),
        Root::Local(_) => None,
    }
}

/// A selection before interpreting its parent type.
#[derive(Clone, Copy, Debug)]
pub enum Selector<'a> {
    /// Position in the struct's declaration.
    Field(usize),
    /// Original tuple position, list index or dictionary key.
    Index(&'a Expr),
    /// TYPE-9, TIME-9: from a `V?` to its V, whose children are the nullable's
    /// own. A read of a value through it raises on a null as told here, and
    /// not at all where a test has proved there is none (ERR-12). An endpoint
    /// operation on the child reads no value, and asks nothing.
    Payload(Option<Raise>),
}

/// One projection with its original operands and source site (EXPR-2, ERR-14).
#[derive(Clone, Copy, Debug)]
pub struct Step<'a> {
    /// The expression selected from, before evaluating the selector.
    pub base: &'a Expr,
    /// The selection made on the base.
    pub selector: Selector<'a>,
    /// Where this projection occurs.
    pub at: Location,
}

/// The path to a child or a place in `out` (TIME-1, END-11).
#[derive(Debug)]
pub struct Path<'a> {
    /// The local or binding the path starts at.
    pub root: Root,
    /// Each selection once, from root to child. For evaluation order
    /// see [`key_before_parent`] (EXPR-2, IDX-2).
    pub steps: Vec<Step<'a>>,
}

impl<'a> Path<'a> {
    /// The steps that name a place: a nullable has the places of its V.
    pub fn places(self) -> impl Iterator<Item = Step<'a>> {
        self.steps
            .into_iter()
            .filter(|step| !matches!(step.selector, Selector::Payload(_)))
    }

    /// Whether the path goes through a nullable with children (TYPE-9).
    pub fn through_nullable(&self) -> bool {
        self.steps
            .iter()
            .any(|step| matches!(step.selector, Selector::Payload(_)))
    }
}

/// EXPR-2, IDX-2: a named `getitem_` key written before its container
/// is evaluated before the parent's selectors, including at a binding.
pub fn key_before_parent(base: &Expr, index: &Expr) -> bool {
    base.at.file == index.at.file && index.at.span.end <= base.at.span.start
}

/// Split a field and index chain rooted in a local or bound child (END-8).
pub fn path(mut value: &Expr) -> Option<Path<'_>> {
    let mut steps = Vec::new();
    let root = loop {
        let (base, selector) = match &value.kind {
            // TYPE-9: only a nullable with children is passed through.
            ExprKind::NullRead {
                value: base, raise, ..
            } if has_members(&value.ty) => (base, Selector::Payload(Some(*raise))),
            // ERR-12: a proved binding is read as its V.
            ExprKind::Narrowed(local) if !steps.is_empty() && has_members(&value.ty) => {
                steps.push(Step {
                    base: value,
                    selector: Selector::Payload(None),
                    at: value.at,
                });
                break Root::Local(*local);
            }
            ExprKind::PresentChild(base) if !steps.is_empty() && has_members(&value.ty) => {
                (base, Selector::Payload(None))
            }
            ExprKind::Field { base, member } => (base, Selector::Field(*member)),
            ExprKind::Index { base, index } => (base, Selector::Index(index)),
            ExprKind::BoundChild(local) => break Root::Bound(*local),
            _ => break Root::Local(value.local_read()?),
        };
        steps.push(Step {
            base,
            selector,
            at: value.at,
        });
        value = base;
    };
    steps.reverse();
    Some(Path { root, steps })
}

/// A typed read cannot cross a property of a non-struct (TIME-1, CAP-1).
/// Recognise that before a target evaluates any earlier selectors.
pub fn read_path(value: &Expr) -> Option<Path<'_>> {
    let path = path(value)?;
    for step in &path.steps {
        if matches!(step.selector, Selector::Field(_)) {
            step.read()?;
        }
    }
    Some(path)
}

/// TIME-7: whether an endpoint declared `from` is passed on to a place declared
/// `place`, as the delta it received ([`Type::passes_delta`]). The place has its
/// type or the nullable of it.
pub fn passes_to(from: &Type, place: &Type) -> bool {
    from.passes_delta()
        && (place == from || matches!(place, Type::Nullable(inner) if **inner == *from))
}

/// What `value` names, where it is the read of an endpoint: the read without
/// its check (ERR-14), without the proof that it is not null (ERR-12), and
/// without the nullable that its place makes of it (TYPE-14). An input passed on
/// (TIME-7) reads no value, and needs none of these.
pub fn named(mut value: &Expr) -> &Expr {
    loop {
        value = match &value.kind {
            ExprKind::CheckedChild {
                read: inner,
                result: false,
                ..
            }
            | ExprKind::PresentChild(inner)
            | ExprKind::NullableValue(inner) => inner,
            ExprKind::OrNull { result, .. } => match read_or_null(result) {
                Some(inner) => inner,
                None => return value,
            },
            _ => return value,
        };
    }
}

/// The endpoint that `result` reads, where it is the checked read that a
/// nullable place takes as null where it fails (ERR-14, ERR-15). `None` for a
/// result that is a value of the program.
pub fn read_or_null(result: &Expr) -> Option<&Expr> {
    match &result.kind {
        ExprKind::CheckedWhole(read)
        | ExprKind::CheckedChild {
            read, result: true, ..
        } => Some(read),
        _ => None,
    }
}

/// What the typed parent selects in a child read (TIME-1, TIME-9).
#[derive(Debug)]
pub enum Read<'a> {
    /// Struct field in declaration order.
    Field(usize),
    /// Literal tuple position.
    Tuple(i64),
    /// List position, checked at use (EXPR-7).
    Position(&'a Expr),
    /// Dictionary key (END-8).
    Key(&'a Expr),
    /// The V of a nullable ([`Selector::Payload`]).
    Payload(Option<Raise>),
}

fn literal(index: &Expr) -> Option<i64> {
    match index.kind {
        ExprKind::Literal(Value::Int(position)) => Some(position),
        _ => None,
    }
}

impl<'a> Step<'a> {
    /// The selection supported by the base expression's type (TIME-1).
    pub fn read(self) -> Option<Read<'a>> {
        Some(match (&self.base.ty, self.selector) {
            (_, Selector::Payload(raise)) => Read::Payload(raise),
            (
                Type::Named {
                    kind: NamedKind::Struct,
                    ..
                },
                Selector::Field(member),
            ) => Read::Field(member),
            (Type::Tuple(_), Selector::Index(index)) => Read::Tuple(literal(index)?),
            (Type::List { .. }, Selector::Index(index)) => Read::Position(index),
            (Type::Dict { .. }, Selector::Index(index)) => Read::Key(index),
            _ => return None,
        })
    }

    /// An invalidation step (END-11). Even a tuple position keeps its
    /// expression here. A dictionary entry has no such position. A nullable's
    /// V has none of its own ([`Path::places`]).
    pub fn part(self) -> Option<Selector<'a>> {
        match self.selector {
            Selector::Field(_) => Some(self.selector),
            Selector::Index(_) if matches!(self.base.ty, Type::List { .. } | Type::Tuple(_)) => {
                Some(self.selector)
            }
            _ => None,
        }
    }
}

/// Fields and literal tuple positions from a local to a written part
/// (TIME-7, END-11). A list position needs its own admission check.
pub fn constant_path(place: &Expr) -> Option<Vec<usize>> {
    let path = path(place)?;
    let Root::Local(_) = path.root else {
        return None;
    };
    path.places()
        .map(|step| match step.selector {
            Selector::Field(member) => Some(member),
            Selector::Index(index) if matches!(step.base.ty, Type::Tuple(_)) => {
                usize::try_from(literal(index)?).ok()
            }
            _ => None,
        })
        .collect()
}

/// What a child path reaches according to its declaration (TIME-9).
#[derive(Debug, PartialEq)]
pub enum Declared {
    /// A temporal endpoint with this declared type.
    Endpoint(Type),
    /// Part of the value read from an atomic, a window or the nullable of an
    /// abstract struct (TYPE-9, TYPE-11, TIME-9a).
    Payload,
}

/// Follow the declaration, including substituted struct fields (TYPE-4).
/// The caller supplies an input or `out` type by role. A bound child carries
/// its own endpoint type (END-8). Other paths have no declaration here.
pub fn declared(
    program: &Program,
    locals: &[Local],
    value: &Expr,
    endpoint_type: impl FnOnce(LocalId) -> Option<Type>,
) -> Option<Declared> {
    let Path { root, steps } = path(value)?;
    let mut ty = match root {
        Root::Local(local) => endpoint_type(local)?,
        Root::Bound(local) => {
            let Type::Endpoint(held) = &locals[local].ty else {
                return None;
            };
            // TYPE-14: the binding of an `atomic<V>?` reads as a `V?`. A part of
            // it is one of what the V's endpoint holds.
            if steps.is_empty() {
                (**held).clone()
            } else {
                held.omission_removed().clone()
            }
        }
    };
    for step in steps {
        ty = match (ty, step.selector) {
            (Type::Nullable(held), Selector::Payload(_)) => *held,
            (Type::Atomic(_) | Type::RollingWindow { .. }, _) => return Some(Declared::Payload),
            (parent, Selector::Field(member)) => program.field_types(&parent)?.get(member)?.clone(),
            (Type::List { element, .. }, Selector::Index(_)) => *element,
            (Type::Dict { value, .. }, Selector::Index(_)) => *value,
            (Type::Tuple(positions), Selector::Index(index)) => positions
                .get(usize::try_from(literal(index)?).ok()?)?
                .clone(),
            _ => return None,
        };
    }
    Some(Declared::Endpoint(ty))
}

/// Whether an admitted but invalid child reads as null by its type (TIME-9,
/// TYPE-4). The marks on signals and windows only allow omission (TYPE-14): for a
/// window's see [`omitted_payload`].
pub fn optional_child(ty: &Type) -> bool {
    match ty {
        Type::Nullable(held) => !matches!(**held, Type::Signal | Type::RollingWindow { .. }),
        Type::Atomic(held) => matches!(**held, Type::Nullable(_)),
        _ => false,
    }
}

/// Whether the `?` of a child's type says only that it may be left out: of an
/// `atomic<V>?`, V no nullable, or of a window. Its endpoint is that of what is
/// under the mark, and its value is a nullable of what that holds (TYPE-14). The
/// null of an `atomic<W?>?` is its W's.
pub fn omitted_payload(ty: &Type) -> bool {
    matches!(ty, Type::Nullable(marked) if match &**marked {
        Type::Atomic(held) => !matches!(**held, Type::Nullable(_)),
        Type::RollingWindow { .. } => true,
        _ => false,
    })
}

#[cfg(test)]
mod tests {
    //! Check the hook paths lowering supplies to targets on analysed HGL.
    use hgl_analyser::Scalar;
    use hgl_analyser::hir::{Body, Stmt};

    use super::*;
    use crate::tests::{body, program};

    fn hook(body: &Body) -> &[Stmt] {
        let Some(Stmt::Hook { body, .. }) = body.statements.last() else {
            panic!("expected a handler");
        };
        body
    }

    fn returned(body: &Body) -> &Expr {
        let Some(Stmt::Return {
            value: Some(value), ..
        }) = hook(body).last()
        else {
            panic!("expected a return");
        };
        match &value.kind {
            ExprKind::ChildEndpoint { child, .. } => child,
            ExprKind::CheckedChild { read, .. } => read,
            _ => value,
        }
    }

    /// TIME-1, TYPE-4, END-11: a list index keeps its expression, while
    /// the tuple position and the field have known positions.
    #[test]
    fn field_through_a_list_and_tuple() {
        let program = program(&[(
            "m.hgl",
            r#"module m
struct Row<T> { bid: T }
fn f(rows: list<tuple<bool, Row<i64?>>>, i: i64) -> bool {
    when { return valid(rows[i][1].bid) }
}
fn g(pair: tuple<bool, Row<i64>>) -> bool {
    when { return valid(pair[1].bid) }
}
"#,
        )]);
        let f = body(&program, "m", "f");
        let value = returned(f);
        let path = read_path(value).unwrap();
        assert_eq!(path.root, Root::Local(0));
        let [list, tuple, field] = path.steps.as_slice() else {
            panic!("three steps")
        };
        assert!(matches!(list.read(), Some(Read::Position(i)) if i.local_read() == Some(1)));
        assert!(matches!(tuple.read(), Some(Read::Tuple(1))));
        assert!(matches!(field.read(), Some(Read::Field(0))));
        assert!(path.steps.iter().all(|step| step.part().is_some()));
        assert_eq!(constant_path(value), None);
        assert_eq!(
            constant_path(returned(body(&program, "m", "g"))),
            Some(vec![1, 0])
        );
        assert_eq!(
            declared(&program, &f.locals, value, |local| Some(
                f.locals[local].ty.clone()
            )),
            Some(Declared::Endpoint(Type::Nullable(Box::new(Type::Scalar(
                Scalar::I64
            )))))
        );
    }

    /// TIME-9, END-8, END-11: the bound dictionary supplies its own type.
    /// Its variable key identifies an endpoint but no invalidation position.
    #[test]
    fn variable_key_on_a_bound_dictionary() {
        let program = program(&[(
            "m.hgl",
            r#"module m
fn f(books: dict<str, dict<str, i64>>, key: str) -> bool {
    when {
        let book = books["a"]
        return valid(book[key])
    }
}
"#,
        )]);
        let f = body(&program, "m", "f");
        let value = returned(f);
        let path = path(value).unwrap();
        let local = bound_local(value).unwrap();
        assert_eq!(path.root, Root::Bound(local));
        assert_eq!(f.locals[local].name, "book");
        let [step] = path.steps.as_slice() else {
            panic!("one key")
        };
        assert!(matches!(step.read(), Some(Read::Key(key)) if key.local_read() == Some(1)));
        assert!(step.part().is_none());
        assert_eq!(constant_path(value), None);
        assert_eq!(
            declared(&program, &f.locals, value, |_| panic!("bound root")),
            Some(Declared::Endpoint(Type::Scalar(Scalar::I64)))
        );
    }

    /// TYPE-9, TYPE-11: a typed projection can select from a payload
    /// without being another temporal endpoint.
    #[test]
    fn atomic_fields_and_window_positions_are_payload() {
        let program = program(&[(
            "m.hgl",
            r#"module m
struct Row { bid: i64 }
fn f(row: atomic<Row>) -> i64 { when { return row.bid } }
fn g(ticks: rolling_window<i64, 2>) -> i64 { when { return ticks[0] } }
"#,
        )]);
        for name in ["f", "g"] {
            let f = body(&program, "m", name);
            let value = returned(f);
            assert_eq!(
                declared(&program, &f.locals, value, |local| Some(
                    f.locals[local].ty.clone()
                )),
                Some(Declared::Payload)
            );
        }
    }

    /// TIME-1, CAP-1: a property of a native value is no child read.
    #[test]
    fn a_native_property_stops_the_read_before_the_index() {
        let program = program(&[(
            "m.hgl",
            r#"module m
native type Wire { number: i64 }
fn f(rows: list<Wire, 2>) -> i64 { when all_valid(rows) { return rows[0].number } }
"#,
        )]);
        let value = returned(body(&program, "m", "f"));
        assert!(path(value).is_some(), "{value:?}");
        assert!(read_path(value).is_none());
    }

    /// ERR-12, TIME-9: a part of a binding proved not null is a child of the
    /// bound endpoint, and not one of a value read whole.
    #[test]
    fn a_part_of_a_proved_binding_is_an_endpoint() {
        let program = program(&[(
            "m.hgl",
            r#"module m
struct Quote {
    bid: i64
    ask: i64
}
struct Book {
    entry: Quote?
    size: i64
}
fn f(book: Book) -> bool {
    when all_valid(book) {
        let q = book.entry
        if q == null { return false }
        return valid(q.bid)
    }
}
fn g(book: Book) -> Quote {
    when all_valid(book) && all_valid(book.entry) {
        let q = book.entry
        if q == null { return Quote(bid: 0, ask: 0) }
        return q
    }
}
"#,
        )]);
        let f = body(&program, "m", "f");
        let value = returned(f);
        let local = bound_local(value).unwrap();
        assert_eq!(f.locals[local].name, "q");
        let path = path(value).unwrap();
        assert_eq!(path.root, Root::Bound(local));
        assert!(path.through_nullable());
        let [payload, field] = path.steps.as_slice() else {
            panic!("the payload and its field")
        };
        assert!(matches!(payload.read(), Some(Read::Payload(None))));
        assert!(matches!(field.read(), Some(Read::Field(0))));
        assert_eq!(
            declared(&program, &f.locals, value, |_| panic!("bound root")),
            Some(Declared::Endpoint(Type::Scalar(Scalar::I64)))
        );
        // ERR-12: the proved binding itself unwraps its value and is no bound child.
        let whole = returned(body(&program, "m", "g"));
        assert!(matches!(whole.kind, ExprKind::PresentChild(_)));
        assert_eq!(bound_local(whole), None);
    }

    /// ERR-12, NATIVE-6, TYPE-9: a property of a native value reached through
    /// a proved-present binding is not a bound child endpoint.
    #[test]
    fn a_native_property_of_a_proved_binding_is_no_bound_child() {
        let program = program(&[(
            "m.hgl",
            r#"module m
native type Wire { number: i64 }
struct Holder { wire: Wire? }
fn f(holder: Holder) -> i64 {
    when all_valid(holder) {
        let w = holder.wire
        if w == null { return 0 }
        return w.number
    }
}
"#,
        )]);
        let value = returned(body(&program, "m", "f"));
        assert!(matches!(
            &value.kind,
            ExprKind::Field { base, .. } if matches!(base.kind, ExprKind::PresentChild(_))
        ));
        assert_eq!(bound_local(value), None);
        assert!(path(value).is_none());
    }

    /// TIME-9, TYPE-14: only a nullable payload can supply an admitted null.
    #[test]
    fn admitted_null_and_omission() {
        let program = program(&[(
            "m.hgl",
            r#"module m
fn f(b: atomic<list<i64>?>, a: i64?, c: signal?, d: rolling_window<i64, 2>?, e: atomic<list<i64>>?) {
    when {}
}
"#,
        )]);
        let locals = &body(&program, "m", "f").locals;
        assert_eq!(
            locals[..5]
                .iter()
                .map(|local| optional_child(local.ty.omission_removed()))
                .collect::<Vec<_>>(),
            [true, true, false, false, false]
        );
        assert!(!optional_child(&locals[2].ty));
        assert!(!optional_child(&locals[3].ty));
        assert_eq!(
            locals[..5]
                .iter()
                .map(|local| omitted_payload(&local.ty))
                .collect::<Vec<_>>(),
            [false, false, false, true, true]
        );
    }

    /// TYPE-14, END-8: a binding of an `atomic<V>?` child keeps the mark by which
    /// it reads as a `V?`, and a part of it is of what the V's endpoint holds.
    #[test]
    fn a_binding_keeps_the_mark_of_omission() {
        let program = program(&[(
            "m.hgl",
            r#"module m
struct Row { xs: atomic<list<i64>>? }
fn f(row: Row) -> bool {
    when {
        let xs = row.xs
        return valid(xs)
    }
}
"#,
        )]);
        let f = body(&program, "m", "f");
        let value = returned(f);
        assert!(bound_local(value).is_some());
        let Some(Declared::Endpoint(ty)) =
            declared(&program, &f.locals, value, |_| panic!("bound root"))
        else {
            panic!("an endpoint")
        };
        assert!(omitted_payload(&ty), "{ty:?}");
    }

    /// IDX-2, EXPR-2, TIME-9: the named key precedes the parent even
    /// though the row comes first on the path to the child.
    #[test]
    fn a_named_key_can_precede_the_row_selector() {
        let program = program(&[(
            "m.hgl",
            r#"module m
fn f(rows: list<list<i64, 2>, 2>, row: i64, col: i64) -> bool {
    when { return valid(getitem_(key: col, container: rows[row])) }
}
"#,
        )]);
        let child = returned(body(&program, "m", "f"));
        let path = read_path(child).unwrap();
        let [row, col] = path.steps.as_slice() else {
            panic!("two positions")
        };
        let (Some(Read::Position(i)), Some(Read::Position(j))) = (row.read(), col.read()) else {
            panic!("two list selectors")
        };
        assert_eq!((i.local_read(), j.local_read()), (Some(1), Some(2)));
        assert!(!key_before_parent(row.base, i));
        assert!(key_before_parent(col.base, j));
    }

    /// EXPR-2, ERR-14: capture both selectors once in written order.
    /// The binding and the later bounds check have distinct source sites.
    #[test]
    fn binding_keeps_the_original_selectors_and_the_use_site() {
        let program = program(&[(
            "m.hgl",
            r#"module m
fn f(rows: list<list<i64, 2>, 2>, row: i64, col: i64) -> i64 {
    when {
        let held = rows[row][col]
        return held
    }
}
"#,
        )]);
        let f = body(&program, "m", "f");
        let Stmt::Declare {
            local,
            value:
                Some(Expr {
                    kind: ExprKind::ChildEndpointOf(child),
                    ..
                }),
        } = &hook(f)[0]
        else {
            panic!("a child binding")
        };
        let binding = path(child).unwrap();
        let [first, second] = binding.steps.as_slice() else {
            panic!("two positions")
        };
        assert!(matches!(first.read(), Some(Read::Position(i)) if i.local_read() == Some(1)));
        assert!(matches!(second.read(), Some(Read::Position(i)) if i.local_read() == Some(2)));
        assert_eq!(first.at, second.base.at);
        assert_eq!(second.at, child.at);
        let read = returned(f);
        assert_ne!(read.at, child.at);
        let use_path = path(read).unwrap();
        assert_eq!(use_path.root, Root::Bound(*local));
        assert!(use_path.steps.is_empty());
    }
}
