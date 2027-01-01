//! An assignment to a part of `out` that a position or a key of a collection
//! names (TIME-7, GEN-20): `out[i] = value`, `out[key] = value`, and a part
//! below or above one, `out.rows[i].bid = value`, or a part of a nullable
//! with children, `out.bid = value`. Part of the transpiler, the
//! last stage. A path of fields and tuple positions alone is `structs`'.
//!
//! | HGL | C++ |
//! | --- | --- |
//! | An index or a key on the path (EXPR-2, EXPR-3) | held once, in written order, before the value |
//! | A position of a list, `out[i]` | `::hglrt::out_position(view, i)`: counted from the end when negative, and one past the end of a list that grows extends it, as a delta that sets it does (TYPE-16) |
//! | An entry of a dictionary, `out[key]` | `::hglrt::out_entry(view, key)`, added where the dictionary has not the key |
//! | The value, a whole one or a delta (TIME-7) | the publication the part's own form writes (`forms`) |
//! | A null for a field that may be left out (TYPE-14) | `::hglrt::withdraw_part`, from `out` or from the entry that holds the field, where the field has a value: no list is extended and no entry added for it |
//! | An input passed on (TIME-7) | the same inside `::hglrt::passed_on` (`passed`), which runs it where the input has a delta |
//!
//! In a node that can also invalidate `out` or a part of it, the write fails
//! where it gives an invalidated place a value (END-4, END-11), and stands
//! beside one it does not touch: `out[1] = 5` after `invalidate(out[0])`.
//! What the C++ asks depends on what the program shows of the path ([`Reach`]).

use hgl_analyser::ConstInputs;
use hgl_analyser::hir::{Expr, ExprKind, Hook, Value};
use hgl_analyser::{ConstantValue, NamedKind, Type, omission_removed};
use hgl_diagnostics::Location;
use hgl_lower::types::fixed_list_size;

use super::Emitter;
use super::endpoints::declared_child;
use super::names;
use super::nodes::{Kind, OUT, Role};
use super::statements::Scope;
use super::structs::{child_type, may_be_left_out, withdrawn};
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
    /// The view of each nullable with children on the way to it, the outermost
    /// first: its null goes once the write gives V a value (TIME-9).
    nullables: Vec<String>,
    /// How the library reaches the part to take its value (`withdraw_part`): the
    /// view of `out`, or of the innermost dictionary entry on the path, and the
    /// field or the position, as C++ gives it, at each step from there.
    from: (String, Vec<String>),
    /// The non-mutating C++ view of the part: it adds no entry and extends no
    /// list, and is not valid where either is missing.
    seen: String,
}

/// Where a part stands in `out`, by which a write of it is held against the
/// parts that the evaluation has invalidated (TIME-7, END-11).
enum Reach {
    /// The field or the position at each step, all of them known here.
    Known {
        /// The field or the position at each step.
        path: Vec<usize>,
        /// The non-mutating C++ view of the part, checked by
        /// `Invalidation::admit` before `out_position` extends any growing list
        /// on the path.
        probe: String,
        /// True where a step on the path indexes a growing list.
        grows: bool,
    },
    /// An entry of a dictionary, or a part of one. The write adds the entry,
    /// which makes the dictionary valid whatever the entry is given. No
    /// `invalidate` names a part of a dictionary, so the write is held against
    /// the outermost dictionary on the path alone.
    Entry {
        /// The non-mutating C++ view of that dictionary.
        dict: String,
        /// The field or the position at each step to it.
        path: Vec<usize>,
    },
    /// Below a position that only the run gives.
    Run,
}

impl Reach {
    /// The struct field `member` of this part.
    fn field(self, member: usize, lib: &str) -> Self {
        match self {
            Reach::Known {
                mut path,
                probe,
                grows,
            } => {
                path.push(member);
                Reach::Known {
                    path,
                    probe: format!("::{lib}::child<{member}>({probe})"),
                    grows,
                }
            }
            // An entry's parts are the entry's, and a part of what only the
            // run places is placed by the run.
            reach => reach,
        }
    }

    /// The V of this part, a nullable, which stands in the same place.
    fn held(self, lib: &str) -> Self {
        match self {
            Reach::Known { path, probe, grows } => Reach::Known {
                path,
                probe: format!("::{lib}::held_view({probe})"),
                grows,
            },
            reach => reach,
        }
    }

    /// The tuple position `position` of this part.
    fn tuple(self, position: i64, lib: &str) -> Self {
        match (self, usize::try_from(position).ok()) {
            (
                Reach::Known {
                    mut path,
                    probe,
                    grows,
                },
                Some(step),
            ) => {
                path.push(step);
                Reach::Known {
                    path,
                    probe: format!("::{lib}::child<{position}>({probe})"),
                    grows,
                }
            }
            (Reach::Known { .. }, None) => Reach::Run,
            (reach, _) => reach,
        }
    }

    /// The list element at `step` (`None` where only the run gives the
    /// position), using the non-mutating `child` view for `probe` so `admit`
    /// never resizes a growing list before refusing a write (TIME-7, END-11).
    fn list(self, step: Option<usize>, growing: bool, index: &str, at: &str, lib: &str) -> Self {
        match (self, step) {
            (
                Reach::Known {
                    mut path,
                    probe,
                    grows,
                },
                Some(step),
            ) => {
                path.push(step);
                Reach::Known {
                    path,
                    probe: format!("::{lib}::child({probe}, {index}, {at})"),
                    grows: grows || growing,
                }
            }
            (Reach::Known { .. }, None) => Reach::Run,
            (reach, _) => reach,
        }
    }

    /// An entry of the dictionary at this part.
    fn entry(self) -> Self {
        match self {
            Reach::Known { path, probe, .. } => Reach::Entry { dict: probe, path },
            reach => reach,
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
/// window or a nullable without children among them.
fn part(emitter: &mut Emitter, scope: &mut Scope, place: &Expr) -> Option<Part> {
    if let Some(local) = place.local_read() {
        let out = emitter.role(local) == Role::Out;
        let view = emitter.view(&scope.body.locals, local)?;
        return out.then_some(Part {
            view: view.clone(),
            reach: Reach::Known {
                path: Vec::new(),
                probe: view.clone(),
                grows: false,
            },
            nullables: Vec::new(),
            from: (view.clone(), Vec::new()),
            seen: view,
        });
    }
    let lib = runtime::NAMESPACE;
    match &place.kind {
        // TYPE-9: V's children are the nullable's own.
        ExprKind::NullRead { value: base, .. } => {
            let declared = declared_child(emitter, scope, base)?;
            if !super::nullables::with_parts(emitter, &declared) {
                return None;
            }
            let Part {
                view,
                reach,
                mut nullables,
                from,
                seen,
            } = part(emitter, scope, base)?;
            nullables.push(view.clone());
            Some(Part {
                view: format!("::{lib}::held_view({view})"),
                reach: reach.held(lib),
                nullables,
                from,
                seen: format!("::{lib}::held_view({seen})"),
            })
        }
        ExprKind::Field { base, member } => {
            let Type::Named {
                kind: NamedKind::Struct,
                ..
            } = declared_child(emitter, scope, base)?
            else {
                return None;
            };
            let Part {
                view,
                reach,
                nullables,
                mut from,
                seen,
            } = part(emitter, scope, base)?;
            let view = format!("::{lib}::child<{member}>({view})");
            let reach = reach.field(*member, lib);
            from.1.push(member.to_string());
            Some(Part {
                view,
                reach,
                nullables,
                from,
                seen: format!("::{lib}::child<{member}>({seen})"),
            })
        }
        ExprKind::Index { base, index } => {
            let parent = declared_child(emitter, scope, base)?;
            let Part {
                view,
                reach,
                nullables,
                mut from,
                seen,
            } = part(emitter, scope, base)?;
            match parent {
                Type::Tuple(_) => {
                    let ExprKind::Literal(Value::Int(position)) = index.kind else {
                        return None;
                    };
                    let view = format!("::{lib}::child<{position}>({view})");
                    let reach = reach.tuple(position, lib);
                    from.1.push(position.to_string());
                    Some(Part {
                        view,
                        reach,
                        nullables,
                        from,
                        seen: format!("::{lib}::child<{position}>({seen})"),
                    })
                }
                Type::List { size, .. } => {
                    let size = fixed_list_size(size.as_ref()).map(|size| &size.value);
                    let step = known_position(emitter, index, size);
                    let at = emitter.source_location(index.at);
                    let index = held(emitter, scope, "index", index);
                    let view = format!("::{lib}::out_position({view}, {index}, {at})");
                    let reach = reach.list(step, size.is_none(), &index, &at, lib);
                    let seen = format!("::{lib}::child({seen}, {index}, {at})");
                    from.1.push(index);
                    Some(Part {
                        view,
                        reach,
                        nullables,
                        from,
                        seen,
                    })
                }
                Type::Dict { .. } => {
                    let key = held(emitter, scope, "key", index);
                    let reach = reach.entry();
                    let view = format!("::{lib}::out_entry({view}, {key})");
                    let from = (view.clone(), Vec::new());
                    Some(Part {
                        view,
                        reach,
                        nullables,
                        from,
                        seen: format!("::{lib}::keyed_child({seen}, {key})"),
                    })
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
    let Some(Part {
        view,
        reach,
        nullables,
        from: (root, steps),
        seen,
    }) = part(emitter, scope, place)
    else {
        return false;
    };
    let ty = child_type(emitter, scope, place);
    let passed = emitter.passed_on(scope, value, &ty);
    if passed.is_none() && super::windows::refuses_whole(emitter, value) {
        return true;
    }
    let ty = omission_removed(emitter.program, &ty).clone();
    // EXPR-3: the value is evaluated before the place is written, so before
    // the place adds an entry or a position.
    let written = match &passed {
        Some(_) => String::new(),
        None => emitter.expression(scope, value),
    };
    let outer = INDENT.repeat(depth);
    let mut given = names::temporary("given", emitter.temporary());
    // TIME-7: an input passed on that received nothing writes nothing, so all
    // that follows stands inside.
    let mut depth = if let Some(passed) = &passed {
        text.push_str(&format!("{outer}{}\n", passed.opened(&given)));
        depth + 1
    } else {
        text.push_str(&format!("{outer}const auto& {given} = {written};\n"));
        depth
    };
    // TYPE-14: a null leaves such a field out. What follows writes what the value
    // holds, and does not run for a null: it adds no position.
    let withdraws = passed.is_none() && may_be_left_out(emitter, scope, place);
    if withdraws {
        let held = names::temporary("held", emitter.temporary());
        text.push_str(&format!(
            "{outer}::{}::give_or_withdraw({given}, [&](const auto& {held}) {{\n",
            runtime::NAMESPACE
        ));
        given = held;
        depth += 1;
    }
    let target = names::temporary("place", emitter.temporary());
    let indent = INDENT.repeat(depth);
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
                // TIME-7, END-11: admit before `out_position` extends any
                // growing list on the path so a refused write never resizes
                // `out`.
                Reach::Known { path, probe, grows } if marks && grows => {
                    let checked = emitter.admitted_part(&probe, &path, &given);
                    text.push_str(&format!("{indent}{checked};\n"));
                }
                Reach::Known { path, .. } => {
                    admitted = emitter.admitted_part(&target, &path, &given);
                }
                // Before the entry is added, and before any list on the path
                // to the dictionary is extended.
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
    // Innermost first: a V within another gives that one its value.
    for nullable in nullables.iter().rev() {
        let lib = runtime::NAMESPACE;
        text.push_str(&format!("{indent}::{lib}::settle_null({nullable});\n"));
    }
    if withdraws {
        let withdrawn = withdrawn(emitter, &root, &steps, at);
        // A part with no value has none to lose: nothing is added on the way to it,
        // and the evaluation has no write (END-4).
        text.push_str(&format!(
            "{outer}}}, [&] {{ if (::{}::fn_valid({seen})) {{ {withdrawn} }} }});\n",
            runtime::NAMESPACE
        ));
    }
    if passed.is_some() {
        text.push_str(&format!("{outer}}});\n"));
    }
    true
}
