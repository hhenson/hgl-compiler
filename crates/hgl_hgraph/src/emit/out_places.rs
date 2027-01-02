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
//! | A delta for an entry or a part of one (TIME-7g) | the write inside `if (::hglrt::entry_takes<place>(entry, given, where))`: one that gives an absent entry nothing adds no key. `::hglrt::check_position` before it fails for a position outside a fixed list |
//! | The value, a whole one or a delta (TIME-7) | the publication the part's own form writes (`forms`) |
//! | A null for a field that may be left out (TYPE-14) | `::hglrt::withdraw_part`, from `out` or from the entry that holds the field, where the field has a value: no list is extended and no entry added for it |
//! | An input passed on (TIME-7) | the same inside `::hglrt::passed_on` (`passed`), which runs it where the input has a delta |
//!
//! In a node that can also invalidate `out` or a part of it, the write fails
//! where it gives an invalidated place a value (END-4, END-11), and stands
//! beside one it does not touch: `out[1] = 5` after `invalidate(out[0])`.
//! The C++ asks before it writes, whether the program shows the whole path or
//! only the run gives a position on it ([`Step`]), so a write that fails
//! publishes nothing and extends no list.

use hgl_analyser::ConstInputs;
use hgl_analyser::hir::{Expr, ExprKind, Hook, Value};
use hgl_analyser::{ConstantValue, NamedKind, Type, omission_removed};
use hgl_diagnostics::Location;
use hgl_lower::types::fixed_list_size;

use super::Emitter;
use super::endpoints::declared_child;
use super::names;
use super::nodes::{Kind, Role};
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
    /// The same of the innermost dictionary entry on the path. `None` where there
    /// is none, or where the path goes on to a position of a list that grows: the
    /// write gives that list a length, and so the entry something (TYPE-16).
    entry: Option<Entry>,
}

/// The innermost dictionary entry on the path of a part.
struct Entry {
    /// Its non-mutating C++ view.
    seen: String,
    /// The C++ statements that check each position below it in a fixed list which the
    /// program does not show to be there (EXPR-3). A write that gives the entry nothing
    /// does not reach `out_position`, which looks the position up.
    checks: Vec<String>,
}

/// One step of a path in `out`.
enum Step {
    /// A field, or a position that the program shows.
    Known(usize),
    /// The C++ of a position that only the run gives, counted from the start.
    Run(String),
}

impl Step {
    /// The step as a C++ expression.
    fn written(&self) -> String {
        match self {
            Step::Known(step) => step.to_string(),
            Step::Run(position) => position.clone(),
        }
    }
}

/// Where a part stands in `out`, by which a write of it is held against the
/// parts that the evaluation has invalidated (TIME-7, END-11).
///
/// No `invalidate` names a part of a dictionary, and a write of an entry makes
/// the dictionary valid. So for an entry, or a part
/// of one, this is the place of the outermost dictionary on the path.
struct Reach {
    /// The field or the position at each step.
    path: Vec<Step>,
    /// The C++ view of the part that adds no entry and extends no list, for
    /// `Invalidation::admit` to look at before the write.
    probe: String,
    /// True where a step on the path indexes a growing list.
    grows: bool,
    /// True where the write is of an entry of the dictionary at `path`, or of
    /// a part of one.
    entry: bool,
}

impl Reach {
    /// The struct field or the tuple position `member` of this part.
    fn child(mut self, member: usize, lib: &str) -> Self {
        if !self.entry {
            self.path.push(Step::Known(member));
            self.probe = format!("::{lib}::child<{member}>({})", self.probe);
        }
        self
    }

    /// The V of this part, a nullable, which stands in the same place.
    fn held(mut self, lib: &str) -> Self {
        if !self.entry {
            self.probe = format!("::{lib}::held_view({})", self.probe);
        }
        self
    }

    /// The list element at `step` (`None` where only the run gives the
    /// position), which the C++ `index` names.
    fn list(
        mut self,
        step: Option<usize>,
        growing: bool,
        index: &str,
        at: &str,
        lib: &str,
    ) -> Self {
        if !self.entry {
            let list = &self.probe;
            self.path.push(step.map_or_else(
                || Step::Run(format!("::{lib}::list_place({list}, {index}, {at})")),
                Step::Known,
            ));
            self.probe = format!("::{lib}::child({list}, {index}, {at})");
            self.grows |= growing;
        }
        self
    }

    /// An entry of the dictionary at this part.
    fn entry(mut self) -> Self {
        self.entry = true;
        self
    }

    /// The field or the position at each step, where the program shows them all.
    fn known(&self) -> Option<Vec<usize>> {
        // `collect` into an `Option` gives `None` at the first step that is not known.
        self.path
            .iter()
            .map(|step| match step {
                Step::Known(step) => Some(*step),
                Step::Run(_) => None,
            })
            .collect()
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
            reach: Reach {
                path: Vec::new(),
                probe: view.clone(),
                grows: false,
                entry: false,
            },
            nullables: Vec::new(),
            from: (view.clone(), Vec::new()),
            seen: view,
            entry: None,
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
                entry,
            } = part(emitter, scope, base)?;
            nullables.push(view.clone());
            Some(Part {
                view: format!("::{lib}::held_view({view})"),
                reach: reach.held(lib),
                nullables,
                from,
                seen: format!("::{lib}::held_view({seen})"),
                entry,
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
                entry,
            } = part(emitter, scope, base)?;
            let view = format!("::{lib}::child<{member}>({view})");
            let reach = reach.child(*member, lib);
            from.1.push(member.to_string());
            Some(Part {
                view,
                reach,
                nullables,
                from,
                seen: format!("::{lib}::child<{member}>({seen})"),
                entry,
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
                entry,
            } = part(emitter, scope, base)?;
            match parent {
                Type::Tuple(_) => {
                    let ExprKind::Literal(Value::Int(position)) = index.kind else {
                        return None;
                    };
                    let view = format!("::{lib}::child<{position}>({view})");
                    let reach = reach.child(usize::try_from(position).ok()?, lib);
                    from.1.push(position.to_string());
                    Some(Part {
                        view,
                        reach,
                        nullables,
                        from,
                        seen: format!("::{lib}::child<{position}>({seen})"),
                        entry,
                    })
                }
                Type::List { size, .. } => {
                    let size = fixed_list_size(size.as_ref()).map(|size| &size.value);
                    let step = known_position(emitter, index, size);
                    let at = emitter.source_location(index.at);
                    let index = held(emitter, scope, "index", index);
                    let entry = entry.filter(|_| size.is_some()).map(|mut entry| {
                        let there = matches!(
                            (step, size),
                            (Some(step), Some(ConstantValue::Int(size)))
                                if i64::try_from(step).is_ok_and(|step| step < *size)
                        );
                        if !there {
                            entry.checks.push(format!(
                                "::{lib}::check_position<decltype({view})>({index}, {at});"
                            ));
                        }
                        entry
                    });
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
                        entry,
                    })
                }
                Type::Dict { .. } => {
                    let key = held(emitter, scope, "key", index);
                    let reach = reach.entry();
                    let view = format!("::{lib}::out_entry({view}, {key})");
                    let from = (view.clone(), Vec::new());
                    let seen = format!("::{lib}::keyed_child({seen}, {key})");
                    Some(Part {
                        view,
                        reach,
                        nullables,
                        from,
                        entry: Some(Entry {
                            seen: seen.clone(),
                            checks: Vec::new(),
                        }),
                        seen,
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
        entry,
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
    // TIME-7g: a delta that gives an absent entry nothing is no write. Asked before the
    // entry is added, and before an `invalidate` is held against the write.
    let changes = passed.is_some() || matches!(value.ty, Type::Delta(_));
    let asked = entry.filter(|_| changes);
    // EXPR-3: a quiet input does not hide a position outside a fixed list.
    if passed.is_some()
        && let Some(Entry { checks, .. }) = &asked
    {
        for check in checks {
            text.push_str(&format!("{outer}{check}\n"));
        }
    }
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
    let around = INDENT.repeat(depth);
    if let Some(Entry { seen, checks }) = &asked {
        // EXPR-3: a position outside a list fails, also where nothing would be written.
        if passed.is_none() {
            for check in checks {
                text.push_str(&format!("{around}{check}\n"));
            }
        }
        let at = emitter.source_location(at);
        let lib = runtime::NAMESPACE;
        text.push_str(&format!(
            "{around}if (::{lib}::entry_takes<decltype({view})>({seen}, {given}, {at})) {{\n"
        ));
        depth += 1;
    }
    let target = names::temporary("place", emitter.temporary());
    let indent = INDENT.repeat(depth);
    // Empty where the node invalidates nothing, or writes nothing else.
    let marks = !emitter.admitted_designation("").is_empty();
    let mut admitted = given.clone();
    match reach.known() {
        // The write neither extends a list nor adds an entry, so the part
        // itself is looked at as the value is given to it.
        Some(path) if !reach.grows && !reach.entry => {
            admitted = emitter.admitted_part(&target, &path, &given);
        }
        // TIME-7, END-11: looked at before `out_position` extends a list and
        // `out_entry` adds an entry, so a refused write leaves `out` as it was.
        Some(path) if marks => {
            let checked = emitter.admitted_part(&reach.probe, &path, &given);
            text.push_str(&format!("{indent}{checked};\n"));
        }
        None if marks => {
            let path: Vec<String> = reach.path.iter().map(Step::written).collect();
            let at = emitter.source_location(at);
            text.push_str(&format!(
                "{indent}{INVALIDATED}.admit({}, {{{}}}, {given}, {at});\n",
                reach.probe,
                path.join(", ")
            ));
        }
        _ => {}
    }
    text.push_str(&format!("{indent}auto {target} = {view};\n"));
    let published = emitter.temporal_publish(&ty, &target, &admitted, at);
    text.push_str(&format!("{indent}{published}\n"));
    // Innermost first: a V within another gives that one its value.
    for nullable in nullables.iter().rev() {
        let lib = runtime::NAMESPACE;
        text.push_str(&format!("{indent}::{lib}::settle_null({nullable});\n"));
    }
    if asked.is_some() {
        text.push_str(&format!("{around}}}\n"));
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
