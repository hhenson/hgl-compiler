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

use hgl_analyser::hir::{Expr, ExprKind, Hook, Value};
use hgl_analyser::{NamedKind, Type};
use hgl_diagnostics::Location;

use super::Emitter;
use super::endpoints::declared_child;
use super::names;
use super::nodes::{Kind, Role};
use super::statements::Scope;
use super::structs::child_type;
use super::values::INDENT;
use crate::runtime;

/// The view of a part of `out`.
struct Part {
    /// The C++ that gives the view, and adds what the path names.
    view: String,
    /// The path names an entry of a dictionary, which it adds.
    enters: bool,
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
            enters: false,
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
            let Part { view, enters } = part(emitter, scope, base)?;
            let view = format!("::{lib}::child<{member}>({view})");
            Some(Part { view, enters })
        }
        ExprKind::Index { base, index } => {
            let parent = declared_child(emitter, scope, base)?;
            let Part { view, enters } = part(emitter, scope, base)?;
            match parent {
                Type::Tuple(_) => {
                    let ExprKind::Literal(Value::Int(position)) = index.kind else {
                        return None;
                    };
                    let view = format!("::{lib}::child<{position}>({view})");
                    Some(Part { view, enters })
                }
                Type::List { .. } => {
                    let index = held(emitter, scope, "index", index);
                    let at = emitter.source_location(place.at);
                    let view = format!("::{lib}::out_position({view}, {index}, {at})");
                    Some(Part { view, enters })
                }
                Type::Dict { .. } => {
                    let key = held(emitter, scope, "key", index);
                    let view = format!("::{lib}::out_entry({view}, {key})");
                    Some(Part { view, enters: true })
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
    let Some(Part { view, enters }) = part(emitter, scope, place) else {
        return false;
    };
    let ty = child_type(emitter, scope, place);
    if super::nullables::refuses_tuple_delta(emitter, &ty, &value.ty, value.at)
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
    if enters {
        // TIME-7: an entry makes its dictionary valid, whatever it is given.
        text.push_str(&emitter.admitted_designation(&indent));
    }
    text.push_str(&format!("{indent}auto {target} = {view};\n"));
    let admitted = emitter.admitted(&target, &given);
    let published = emitter.temporal_publish(&ty, &target, &admitted, at);
    text.push_str(&format!("{indent}{published}\n"));
    true
}
