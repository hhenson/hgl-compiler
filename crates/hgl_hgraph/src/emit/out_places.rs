//! An assignment to a part of `out` that a position or a key of a collection
//! names (TIME-7, GEN-20): `out[i] = value`, `out[key] = value`, and a part
//! below or above one, `out.rows[i].bid = value`. Part of the transpiler, the
//! last stage. A path of fields and tuple positions alone is `structs`'.
//!
//! | HGL | C++ |
//! | --- | --- |
//! | An index or a key on the path (EXPR-2, EXPR-3) | held once, in written order, before the value |
//! | A position of a list, `out[i]` | `::hglrt::out_position(view, i)`: counted from the end when negative, and one past the end of a list that grows extends it, as a delta that sets it does (TYPE-16) |
//! | An entry of a dictionary, `out[key]` | `::hglrt::out_entry(view, key)`, added where the dictionary has not the key |
//! | The value, a whole one or a delta (TIME-7) | the publication the part's own form writes (`forms`) |
//!
//! In a node that can also invalidate `out` or a part of it, the write fails
//! where it gives an invalidated place a value (END-4, END-11), and stands
//! beside one it does not touch: `out[1] = 5` after `invalidate(out[0])`.
//! What the C++ asks depends on what the program shows of the path ([`Reach`]).

use hgl_analyser::hir::{Expr, ExprKind, Hook, Value};
use hgl_analyser::{ConstantValue, NamedKind, Type};
use hgl_diagnostics::Location;

use super::Emitter;
use super::endpoints::declared_child;
use super::names;
use super::nodes::{Kind, OUT, Role};
use super::statements::Scope;
use super::structs::child_type;
use super::values::INDENT;
use crate::runtime;

/// The mark of an evaluation that has invalidated `out` or a part of it, as
/// `nodes` declares it in the generated code (`hglrt::Invalidation`).
const INVALIDATED: &str = "invalidated_";

/// The view of a part of `out`.
struct Part {
    /// The C++ that gives the view, and adds what the path names.
    view: String,
    /// Where the part stands in `out`.
    reach: Reach,
}

/// Where a part stands in `out`, by which a write of it is held against the
/// parts that the evaluation has invalidated (TIME-7, END-11).
enum Reach {
    /// The field or the position at each step, all of them known here.
    Known(Vec<usize>),
    /// An entry of a dictionary, or a part of one. The write adds the entry,
    /// which makes the dictionary valid whatever the entry is given. No
    /// `invalidate` names a part of a dictionary, so the write is held against
    /// the outermost dictionary on the path alone.
    Entry {
        /// The C++ view of that dictionary.
        dict: String,
        /// The field or the position at each step to it.
        path: Vec<usize>,
    },
    /// Below a position that only the run gives.
    Run,
}

impl Reach {
    /// The part at the field or the position `step` of this one, `None` for a
    /// position that is not known here.
    fn step(self, step: Option<usize>) -> Self {
        match (self, step) {
            (Reach::Known(mut path), Some(step)) => {
                path.push(step);
                Reach::Known(path)
            }
            (Reach::Known(_), None) => Reach::Run,
            // An entry's parts are the entry's, and a part of what only the
            // run places is placed by the run.
            (reach, _) => reach,
        }
    }
}

/// The position that `index` names in a list of `size`, or in one that grows
/// where that is `None`, from the start (EXPR-7). `None` where only the run
/// gives it: an index that is no constant, or one from the end of a list that
/// grows.
fn known_position(emitter: &Emitter, index: &Expr, size: Option<&ConstantValue>) -> Option<usize> {
    let known = emitter.program.known_value(index, &[])?;
    let ExprKind::Literal(Value::Int(position)) = known.kind else {
        return None;
    };
    match (position, size) {
        (0.., _) => usize::try_from(position).ok(),
        (_, Some(ConstantValue::Int(size))) => usize::try_from(size.checked_add(position)?).ok(),
        _ => None,
    }
}

/// The part of `out` that `place` names, its indices and keys held before
/// the statement. `None` for a part of what is one endpoint, an atomic, a
/// window or a nullable among them.
fn part(emitter: &mut Emitter, scope: &mut Scope, place: &Expr) -> Option<Part> {
    if let Some(local) = place.local_read() {
        let out = emitter.role(local) == Role::Out;
        let view = emitter.view(&scope.body.locals, local)?;
        return out.then_some(Part {
            view,
            reach: Reach::Known(Vec::new()),
        });
    }
    let lib = runtime::NAMESPACE;
    match &place.kind {
        ExprKind::Field { base, member } => {
            let Type::Named {
                kind: NamedKind::Struct,
                ..
            } = declared_child(emitter, scope, base)?
            else {
                return None;
            };
            let Part { view, reach } = part(emitter, scope, base)?;
            let view = format!("::{lib}::child<{member}>({view})");
            let reach = reach.step(Some(*member));
            Some(Part { view, reach })
        }
        ExprKind::Index { base, index } => {
            let parent = declared_child(emitter, scope, base)?;
            let Part { view, reach } = part(emitter, scope, base)?;
            match parent {
                Type::Tuple(_) => {
                    let ExprKind::Literal(Value::Int(position)) = index.kind else {
                        return None;
                    };
                    let view = format!("::{lib}::child<{position}>({view})");
                    let reach = reach.step(usize::try_from(position).ok());
                    Some(Part { view, reach })
                }
                Type::List { size, .. } => {
                    let size = size.as_ref().map(|size| &size.value);
                    let reach = reach.step(known_position(emitter, index, size));
                    let index = held(emitter, scope, "index", index);
                    let at = emitter.source_location(place.at);
                    let view = format!("::{lib}::out_position({view}, {index}, {at})");
                    Some(Part { view, reach })
                }
                Type::Dict { .. } => {
                    let key = held(emitter, scope, "key", index);
                    let reach = match reach {
                        Reach::Known(path) => Reach::Entry {
                            dict: view.clone(),
                            path,
                        },
                        reach => reach,
                    };
                    let view = format!("::{lib}::out_entry({view}, {key})");
                    Some(Part { view, reach })
                }
                _ => None,
            }
        }
        _ => None,
    }
}

/// `value`, an index or a key of a place, evaluated once before the rest of
/// the statement (EXPR-2) and held under a name made of `word`.
fn held(emitter: &mut Emitter, scope: &mut Scope, word: &str, value: &Expr) -> String {
    let written = emitter.expression(scope, value);
    if matches!(value.kind, ExprKind::Literal(Value::Int(_))) {
        return written;
    }
    let name = names::temporary(word, emitter.temporary());
    scope.before.push(format!("const auto {name} = {written};"));
    // What it does and reads is done before what follows it.
    scope.acted = false;
    scope.read = false;
    name
}

/// Writes `place = value`, a part of `out`, at `at` and `depth` levels in
/// (TIME-7: `out`'s "admitted piecewise mutation"). False where no form
/// writes such a part.
pub(super) fn assignment(
    emitter: &mut Emitter,
    scope: &mut Scope,
    (place, value): (&Expr, &Expr),
    at: Location,
    depth: usize,
    text: &mut String,
) -> bool {
    if emitter.kind() != Some(Kind::Hook(Hook::When)) {
        return false;
    }
    let Some(Part { view, reach }) = part(emitter, scope, place) else {
        return false;
    };
    let ty = child_type(emitter, scope, place);
    if super::nullables::refuses_tuple_delta(emitter, &ty, &value.ty, value.at)
        || super::losses::refuses_lost_field(emitter, &ty, value)
        || super::windows::refuses_whole(emitter, value)
    {
        return true;
    }
    let written = emitter.expression(scope, value);
    // EXPR-3: the value is evaluated before the place is written, so before
    // the place adds an entry or a position.
    let given = names::temporary("given", emitter.temporary());
    let target = names::temporary("place", emitter.temporary());
    let indent = INDENT.repeat(depth);
    text.push_str(&format!("{indent}const auto& {given} = {written};\n"));
    // Empty where the node invalidates nothing, or writes nothing else.
    let marks = !emitter.admitted_designation("").is_empty();
    match reach {
        // Only the run tells whether the part is one that was invalidated, so
        // the library looks once it is written, as it does after a native that
        // writes `out` (`hglrt::Invalidation::lend`).
        Reach::Run if marks => {
            let inner = INDENT.repeat(depth + 1);
            let published = emitter.temporal_publish(&ty, &target, &given, at);
            let at = emitter.source_location(at);
            text.push_str(&format!(
                "{indent}{INVALIDATED}.lend({OUT}, [&] {{\n\
                 {inner}auto {target} = {view};\n\
                 {inner}{published}\n\
                 {indent}}}, {at});\n"
            ));
        }
        reach => {
            let mut admitted = given.clone();
            match reach {
                Reach::Known(path) => admitted = emitter.admitted_part(&target, &path, &given),
                // Before the entry is added.
                Reach::Entry { dict, path } if marks => {
                    let entered = emitter.admitted_part(&dict, &path, &given);
                    text.push_str(&format!("{indent}{entered};\n"));
                }
                Reach::Entry { .. } | Reach::Run => {}
            }
            text.push_str(&format!("{indent}auto {target} = {view};\n"));
            let published = emitter.temporal_publish(&ty, &target, &admitted, at);
            text.push_str(&format!("{indent}{published}\n"));
        }
    }
    true
}
