//! Where a graph gives a `ref` input a connection whose designation the engine does not keep
//! (TIME-10, FN-16, CTRL-13). Such a graph is refused.
//!
//! ```text
//! noticed(if on { bid } else { ask })     the selection leads to `bid` and then to `ask`. The
//!                                         engine copies the value, so `noticed` would be told
//!                                         of one connection that stays
//! noticed(capture(pick, a, b).value)      the same: `.value` is a copy beside the part, also
//!                                         where that copy goes on with `a` (ERR-8.5)
//! map{keys: ks}(saved_of, take, items)    a scalar split entry tracks presence, but saving it
//!                                         into a `ref` result would not expire on removal (END-10)
//! map{keys: ks}(bid_of, quotes)           a composite split entry goes through `OwnLeaf`, which
//!                                         does not track entry presence apart from value (MAP-8)
//! ```
//!
//! A connection crosses such a boundary where a branch, a member of a `map`, a step of a
//! `reduce` or a `capture` gives it, and where a node of the engine gives its value on. Into
//! one of these it goes with its reference, so nothing is asked of that way.
//!
//! [`Designations::of`] reads the lowered graphs alone. It goes through each of them, and
//! through the graphs that these call, until no answer grows. It takes all that a local is
//! given for what it holds, in whatever order, while keeping the separate fields and fixed
//! positions of a struct, tuple or fixed list apart up to [`MAX_DEPTH`] (TYPE-5, #6048). So it
//! can refuse a use that the engine has right, and passes none that it has not. Only a use by a
//! node with a `ref` input or a `ref` result is ever refused.
//!
//! An argument of a `capture` is asked of on the way in too. Where the part gives it to a
//! `ref` input, a new part starts by its designation and not by its value (ERR-8.3), and the
//! engine has no such start:
//!
//! ```text
//! fn passes(x: i64) -> bool => noticed(x)
//! capture(passes, offer(on, a))           refused, as `capture(noticed, offer(on, a))` is
//! ```

use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use hgl_analyser::{ConstantValue, Detail, NamedKind, Program, Scalar, Signature, Type};
use hgl_diagnostics::Location;
use hgl_lower::Lowered;
use hgl_lower::each::{Each, Over};
use hgl_lower::references::follow::Path as FollowPath;
use hgl_lower::selection::{Graph, Output, Step};
use hgl_lower::services::BodyId;
use hgl_lower::simple::Simple;
use hgl_lower::statement::{Inside, Statement};
use hgl_lower::types::{field_of, fields_of, fixed_list_size};
use hgl_lower::wire::shape::abstract_type;
use hgl_lower::wire::{
    Call, FixedFold, FixedMap, FixedSource, Follow, Join, KeyedMap, MapSource, Membership, Operand,
    Parts, Position, ReadKind, Replacement, Selector, StructOp, Unwritten, Wired,
};

use crate::collections::{Entries, Keyed};
use crate::composites::Shape;

/// How deep per-field tracking descends before folding deeper parts into their parent.
const MAX_DEPTH: usize = 8;

/// Maximum materialized nodes in a single [`Carried`] tree before collapsing conservatively via
/// [`Carried::flatten_whole`], preventing exponential blowup on shared DAG constructions.
const MAX_NODES: usize = 1024;

/// Maximum distinct paths kept per parameter in one [`PathSet`] before collapsing that
/// parameter to a sticky whole-subtree dependency ([`PathStep::All`], FN-16c).
const MAX_PARAM_PATHS: usize = 64;

/// Identifies one field of a struct (by name, so multiple inheritance aligns parent and child
/// fields, TYPE-3) or one position of a tuple or fixed list (by index).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum PartKey {
    Field(String),
    Index(usize),
}

/// One step in a path from a composite parameter or connection.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum PathStep {
    /// A specific struct field (by name) or tuple/fixed-list slot (by index).
    Part(PartKey),
    /// Any element of a list, preserving the element's own field level (MAP-7, CTRL-15).
    Any,
    /// Whole subtree from this point down: once flattened at [`MAX_DEPTH`] or across an
    /// untracked boundary, no later projection may narrow past it (FN-16c, CTRL-13).
    All,
}

/// A path of field or list steps from a composite parameter or connection.
type FieldPath = Vec<PathStep>;

/// Paths tracked for one graph parameter inside a [`PathSet`].
#[derive(Clone, Debug, PartialEq, Eq)]
enum ParamEntries {
    /// Specific paths (at most [`MAX_PARAM_PATHS`], none equal to `[PathStep::All]`).
    Exact(BTreeSet<FieldPath>),
    /// Sticky whole-subtree dependency `[PathStep::All]`: once collapsed, further joins or
    /// projections for this parameter stay `Whole` so fixed-point rounds remain monotone.
    Whole,
}

/// Bounded, monotone set of `(parameter, path)` dependencies.
#[derive(Clone, Default, Debug, PartialEq, Eq)]
struct PathSet(BTreeMap<usize, ParamEntries>);

impl PathSet {
    fn singleton(param: usize, path: FieldPath) -> Self {
        let entry = if path.as_slice() == [PathStep::All] {
            ParamEntries::Whole
        } else {
            ParamEntries::Exact(BTreeSet::from([path]))
        };
        Self(BTreeMap::from([(param, entry)]))
    }

    fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Joins `other` into `self`, returning whether anything grew.
    fn join(&mut self, other: &Self) -> bool {
        let mut changed = false;
        for (&param, other_entries) in &other.0 {
            match self.0.entry(param) {
                Entry::Vacant(slot) => {
                    slot.insert(other_entries.clone());
                    changed = true;
                }
                Entry::Occupied(mut slot) => {
                    let overflow = match (slot.get_mut(), other_entries) {
                        (ParamEntries::Whole, _) => false,
                        (entry, ParamEntries::Whole) => {
                            *entry = ParamEntries::Whole;
                            changed = true;
                            false
                        }
                        (ParamEntries::Exact(mine), ParamEntries::Exact(theirs)) => {
                            let mut overflow = false;
                            for path in theirs {
                                if path.as_slice() == [PathStep::All] {
                                    overflow = true;
                                    break;
                                }
                                if mine.insert(path.clone()) {
                                    changed = true;
                                    if mine.len() > MAX_PARAM_PATHS {
                                        overflow = true;
                                        break;
                                    }
                                }
                            }
                            overflow
                        }
                    };
                    if overflow {
                        *slot.get_mut() = ParamEntries::Whole;
                        changed = true;
                    }
                }
            }
        }
        changed
    }

    /// Transforms every tracked path with `f`, normalizing any `[PathStep::All]` to `Whole`.
    fn map_paths(&self, f: impl Fn(&[PathStep]) -> FieldPath) -> Self {
        let mut out = BTreeMap::new();
        for (&param, entries) in &self.0 {
            let mapped = match entries {
                ParamEntries::Whole => ParamEntries::Whole,
                ParamEntries::Exact(paths) => {
                    let mut next = BTreeSet::new();
                    let mut whole = false;
                    for path in paths {
                        let mapped = f(path);
                        if mapped.as_slice() == [PathStep::All] {
                            whole = true;
                            break;
                        }
                        next.insert(mapped);
                    }
                    if whole {
                        ParamEntries::Whole
                    } else {
                        ParamEntries::Exact(next)
                    }
                }
            };
            out.insert(param, mapped);
        }
        Self(out)
    }

    /// Projects every tracked path onto `step`.
    fn project(&self, step: &PathStep) -> Self {
        self.map_paths(|path| extend_path(path, step))
    }

    /// Marks every tracked path as a whole-subtree dependency so later projections cannot
    /// narrow it (FN-16c, CTRL-13).
    fn mark_all(&self) -> Self {
        self.map_paths(whole_path)
    }

    /// Visits every `(parameter, path)` pair in `self`.
    fn for_each(&self, mut f: impl FnMut(usize, &[PathStep])) {
        const WHOLE: &[PathStep] = &[PathStep::All];
        for (&param, entries) in &self.0 {
            match entries {
                ParamEntries::Whole => f(param, WHOLE),
                ParamEntries::Exact(paths) => {
                    for path in paths {
                        f(param, path);
                    }
                }
            }
        }
    }
}

/// Why the designation of a connection is lost.
///
/// A connection can have several reasons, and the last of them in this order is the one that
/// is reported. So a reason only ever moves down the list, and [`Designations::of`] ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Lost {
    /// CTRL-13. The value of a selection.
    Selected,
    /// What a `map` gives.
    Mapped,
    /// What a `reduce` gives, or a side of its step.
    Reduced,
    /// The value of a `capture`.
    Captured,
    /// A connection whose value a node of the engine gives on.
    Copied,
    /// END-10. An entry that a live key chooses, where the engine has no resolver for it.
    Chosen,
    /// MAP-8. A composite entry of a split argument, in a `map` that can have a member without it.
    Missing,
}

impl Lost {
    /// How many there are.
    const COUNT: usize = Self::Missing as usize + 1;

    /// What the connection is called in a refusal.
    fn what(self) -> &'static str {
        match self {
            Self::Selected => "a `ref` input that is given what an `if` or a `switch` gives",
            Self::Mapped => "a `ref` input that is given what a `map` makes of a reference",
            Self::Reduced => {
                "a `ref` input that is given what a `reduce` gives, or a side of its step"
            }
            Self::Captured => "a `ref` input that is given the value of a `capture`",
            Self::Copied => "a `ref` input that is given another form of a reference",
            Self::Chosen => "a `ref` input that is given a part of an entry that a key selects",
            Self::Missing => {
                "a `ref` input that is given an entry that a member of a `map` can lack"
            }
        }
    }
}

/// A `capture` whose result holds a reference behind a node that does not say what it leads to
/// as the part ends. The value would stay where it has to go on (ERR-8.5, #5501).
const KEPT: &str =
    "a `capture` of what a `map` or a `reduce` makes of a reference, or of another form of one";
/// A `capture` that gives an argument to a `ref` input, itself or through graph calls.
pub(crate) const REFERRED: &str = "a `capture` that gives a connection to a `ref` parameter";
/// A `ref` result that samples a split entry that a member of a `map` can lack: the engine
/// tracks its presence (`NamedLink::Split`) but does not expire a saved `To::At` on removal
/// (END-10, MAP-8).
const SAMPLED_MISSING: &str =
    "a `ref` result that samples an entry that a member of a `map` can lack";

/// A use that is refused: where it is, and what it is.
type Refused = (Location, &'static str);

/// Extends `path` by one step, capping at [`MAX_DEPTH`] with [`PathStep::All`] so no later
/// projection can narrow a truncated path.
fn extend_path(path: &[PathStep], step: &PathStep) -> FieldPath {
    if path.last() == Some(&PathStep::All) {
        return path.to_vec();
    }
    let mut extended = path.to_vec();
    if extended.len() < MAX_DEPTH {
        extended.push(step.clone());
    } else {
        extended.push(PathStep::All);
    }
    extended
}

/// Marks `path` as a whole-subtree dependency that later projections cannot narrow.
fn whole_path(path: &[PathStep]) -> FieldPath {
    if path.last() == Some(&PathStep::All) {
        path.to_vec()
    } else {
        let mut out = path.to_vec();
        out.push(PathStep::All);
        out
    }
}

/// What is known of a single connection, or of every untracked part of a composite.
#[derive(Clone, Default, PartialEq, Eq)]
struct Info {
    /// The parameters of the graph (and paths within them) that this can be.
    parameters: PathSet,
    /// The parameter paths whose `missing` status can flow into this `ref` result when a
    /// wrapper graph returns a node that designates or samples them (END-10, MAP-8).
    missing_from: PathSet,
    /// Whether it can be the `ref` result of a node.
    made: bool,
    /// Whether it can be an entry of a dictionary, which leads elsewhere as the key changes.
    chosen: bool,
    /// Whether it can be a scalar split entry of a `map` that a member can lack.
    missing: bool,
    /// Whether it can be an argument of the `capture` whose part this is in.
    argument: bool,
    /// The boundary behind which its designation is lost, if it crossed one.
    lost: Option<Lost>,
    /// Whether it crossed one that gives the value on, and not the endpoint that this was of,
    /// to a `capture` around it. An `if`, a `switch` and another `capture` give both.
    copied: bool,
}

impl Info {
    fn join(&mut self, other: &Self) {
        self.parameters.join(&other.parameters);
        self.missing_from.join(&other.missing_from);
        self.made |= other.made;
        self.chosen |= other.chosen;
        self.missing |= other.missing;
        self.argument |= other.argument;
        // `None` is less than any reason.
        self.lost = self.lost.max(other.lost);
        self.copied |= other.copied;
    }

    /// Projects this information onto field or list step `step`.
    fn project(&self, step: &PathStep) -> Self {
        Self {
            parameters: self.parameters.project(step),
            ..self.clone()
        }
    }

    /// Marks every parameter path in `self` as a whole-subtree dependency so later projections
    /// cannot narrow it after flattening (FN-16c, CTRL-13).
    fn mark_all(self) -> Self {
        Self {
            parameters: self.parameters.mark_all(),
            missing_from: self.missing_from.mark_all(),
            ..self
        }
    }

    /// The same where its designation is lost for the reason `why`.
    fn without(mut self, why: Lost) -> Self {
        self.lost = self.lost.max(Some(why));
        self
    }

    /// The same behind `boundary`. A connection that is no reference has none to lose.
    fn behind(mut self, boundary: Lost) -> Self {
        if self.made
            || self.chosen
            || self.missing
            || !self.parameters.is_empty()
            || !self.missing_from.is_empty()
        {
            self = self.without(boundary);
            self.copied |= boundary != Lost::Captured;
        }
        // What is given on is a connection of the boundary.
        self.argument = false;
        self
    }
}

/// What is known of a connection, keeping separate fields and fixed positions apart where the
/// writer keeps their wires separate (TYPE-5, #6048).
#[derive(Clone, PartialEq, Eq)]
struct Carried {
    /// What is known of the whole connection, and of any part not tracked in `any` or `parts`.
    whole: Info,
    /// What is known of every element of a list, independent of index (MAP-7, CTRL-15).
    any: Option<Box<Carried>>,
    /// What is known of specific struct fields (by name) or tuple/list positions (by index).
    parts: BTreeMap<PartKey, Carried>,
    /// Cached count of materialized [`Carried`] nodes in this subtree (at most [`MAX_NODES`]).
    nodes: usize,
    /// Whether this subtree has collapsed to a whole-subtree summary (`any` and `parts` empty).
    /// Sticky under [`Carried::join`] so loop and interprocedural fixed points stay monotone.
    collapsed: bool,
}

impl Default for Carried {
    fn default() -> Self {
        Self::from_info(Info::default())
    }
}

impl Carried {
    fn from_info(whole: Info) -> Self {
        Self {
            whole,
            any: None,
            parts: BTreeMap::new(),
            nodes: 1,
            collapsed: false,
        }
    }

    fn collapsed(whole: Info) -> Self {
        Self {
            whole,
            any: None,
            parts: BTreeMap::new(),
            nodes: 1,
            collapsed: true,
        }
    }

    fn parameter(local: usize) -> Self {
        Self::from_info(Info {
            parameters: PathSet::singleton(local, Vec::new()),
            ..Info::default()
        })
    }

    /// Recomputes `self.nodes` from its direct children.
    fn recount(&mut self) {
        let mut nodes = 1_usize;
        if let Some(any) = &self.any {
            nodes = nodes.saturating_add(any.nodes);
        }
        for part in self.parts.values() {
            nodes = nodes.saturating_add(part.nodes);
        }
        self.nodes = nodes;
    }

    /// Enforces [`MAX_NODES`], collapsing into a conservative whole-subtree check if exceeded.
    fn enforce_cap(&mut self) {
        if self.collapsed {
            self.any = None;
            self.parts.clear();
            self.nodes = 1;
            return;
        }
        self.recount();
        if self.nodes > MAX_NODES {
            *self = self.flatten_whole();
        }
    }

    /// Wraps an element tree as a list whose positions all carry `elem` (MAP-7, CTRL-15).
    fn of_elements(elem: Self) -> Self {
        if elem == Self::default() {
            Self::default()
        } else {
            let mut made = Self {
                whole: Info::default(),
                any: Some(Box::new(elem.capped(1))),
                parts: BTreeMap::new(),
                nodes: 1,
                collapsed: false,
            };
            made.enforce_cap();
            made
        }
    }

    /// What `self.whole` alone says for step `step`.
    fn project_whole(&self, step: &PathStep) -> Self {
        let info = self.whole.project(step);
        if self.collapsed {
            Self::collapsed(info)
        } else {
            Self::from_info(info)
        }
    }

    /// What is known of field or position `key`.
    fn project(&self, key: PartKey) -> Self {
        if self.collapsed {
            return self.project_whole(&PathStep::Part(key));
        }
        let mut out = if let Some(part) = self.parts.get(&key) {
            part.clone()
        } else {
            self.project_whole(&PathStep::Part(key))
        };
        if let Some(any) = &self.any {
            out.join(any);
        }
        out
    }

    /// Joins every element of a list while keeping each element's own field/position tree
    /// intact (TYPE-5, MAP-7, CTRL-15).
    fn any_element(&self) -> Self {
        if self.collapsed {
            return self.project_whole(&PathStep::Any);
        }
        let mut out = self.project_whole(&PathStep::Any);
        if let Some(any) = &self.any {
            out.join(any);
        }
        for part in self.parts.values() {
            out.join(part);
        }
        out
    }

    /// What is known of the nested path `path`.
    fn project_path(&self, path: &[PathStep]) -> Self {
        let mut current = self.clone();
        for step in path {
            current = match step {
                PathStep::Part(key) => current.project(key.clone()),
                PathStep::Any => current.any_element(),
                PathStep::All => current.flatten_whole(),
            };
        }
        current
    }

    /// What is known of the nested struct/tuple path `keys`.
    fn project_keys(&self, keys: &[PartKey]) -> Self {
        let mut current = self.clone();
        for key in keys {
            current = current.project(key.clone());
        }
        current
    }

    /// Collapses `self` and all tracked parts into a single [`Info`].
    fn flatten(&self) -> Info {
        let mut flat = self.whole.clone();
        if let Some(any) = &self.any {
            flat.join(&any.flatten());
        }
        for part in self.parts.values() {
            flat.join(&part.flatten());
        }
        flat
    }

    /// Collapses `self` into a whole-subtree [`Carried`] whose parameter paths cannot be
    /// narrowed by later projections (FN-16c, CTRL-13).
    fn flatten_whole(&self) -> Self {
        Self::collapsed(self.flatten().mark_all())
    }

    /// Caps tree depth so that `self` sits at `depth` within [`MAX_DEPTH`].
    fn capped(self, depth: usize) -> Self {
        if self.collapsed {
            return self;
        }
        if depth >= MAX_DEPTH {
            return self.flatten_whole();
        }
        let any = self.any.map(|any| Box::new(any.capped(depth + 1)));
        let parts = self
            .parts
            .into_iter()
            .map(|(key, part)| (key, part.capped(depth + 1)))
            .collect();
        let mut out = Self {
            whole: self.whole,
            any,
            parts,
            nodes: 1,
            collapsed: false,
        };
        out.enforce_cap();
        out
    }

    fn join(&mut self, other: &Self) {
        if self == other {
            return;
        }
        if self.collapsed || other.collapsed {
            let mut flat = self.flatten();
            flat.join(&other.flatten());
            *self = Self::collapsed(flat.mark_all());
            return;
        }
        match (&mut self.any, &other.any) {
            (Some(a), Some(b)) => a.join(b),
            (None, Some(b)) => self.any = Some(b.clone()),
            _ => {}
        }
        for (key, part) in &mut self.parts {
            if let Some(other_part) = other.parts.get(key) {
                part.join(other_part);
            } else {
                part.join(&other.project_whole(&PathStep::Part(key.clone())));
            }
        }
        for (key, other_part) in &other.parts {
            if !self.parts.contains_key(key) {
                let mut combined = self.project_whole(&PathStep::Part(key.clone()));
                combined.join(other_part);
                self.parts.insert(key.clone(), combined);
            }
        }
        self.whole.join(&other.whole);
        self.enforce_cap();
    }

    /// Replaces the subtree at `path` with `value`, leaving sibling parts intact.
    fn replace(&self, path: &[PartKey], value: Self, depth: usize) -> Self {
        let Some((first, rest)) = path.split_first() else {
            return value.capped(depth);
        };
        if self.collapsed || depth >= MAX_DEPTH {
            let mut out = self.flatten_whole();
            out.join(&value.flatten_whole());
            return out;
        }
        let mut out = self.clone();
        let updated = self.project(first.clone()).replace(rest, value, depth + 1);
        out.parts.insert(first.clone(), updated);
        out.enforce_cap();
        out
    }

    fn map_info(self, f: &impl Fn(Info) -> Info) -> Self {
        Self {
            whole: f(self.whole),
            any: self.any.map(|any| Box::new(any.map_info(f))),
            parts: self
                .parts
                .into_iter()
                .map(|(key, part)| (key, part.map_info(f)))
                .collect(),
            nodes: self.nodes,
            collapsed: self.collapsed,
        }
    }

    fn without(self, why: Lost) -> Self {
        self.map_info(&|info| info.without(why))
    }

    fn behind(self, boundary: Lost) -> Self {
        self.map_info(&|info| info.behind(boundary))
    }

    fn with_chosen(self) -> Self {
        self.map_info(&|info| Info {
            chosen: true,
            ..info
        })
    }

    fn with_missing(self) -> Self {
        self.map_info(&|info| Info {
            missing: true,
            ..info
        })
    }

    fn with_argument(self) -> Self {
        self.map_info(&|info| Info {
            argument: true,
            ..info
        })
    }

    fn with_copied(self) -> Self {
        self.map_info(&|info| Info {
            copied: true,
            ..info
        })
    }

    /// Substitutes callee parameter paths in `self` with the caller's `given` arguments.
    fn substitute(&self, given: &[Carried], depth: usize) -> Self {
        let mut base = Self {
            whole: Info {
                parameters: PathSet::default(),
                missing_from: PathSet::default(),
                ..self.whole.clone()
            },
            any: None,
            parts: BTreeMap::new(),
            nodes: 1,
            collapsed: self.collapsed,
        };
        self.whole.parameters.for_each(|param, path| {
            if let Some(arg) = given.get(param) {
                base.join(&arg.project_path(path).capped(depth));
            }
        });
        self.whole.missing_from.for_each(|param, path| {
            if let Some(arg) = given.get(param) {
                let flat = arg.project_path(path).flatten();
                base.whole.missing |= flat.missing;
                base.whole.missing_from.join(&flat.parameters);
                base.whole.missing_from.join(&flat.missing_from);
            }
        });
        if let Some(any) = &self.any {
            let substituted = any.substitute(given, depth + 1);
            if base.collapsed || depth >= MAX_DEPTH {
                base.join(&substituted.flatten_whole());
            } else {
                match &mut base.any {
                    Some(existing) => existing.join(&substituted.capped(depth + 1)),
                    None => base.any = Some(Box::new(substituted.capped(depth + 1))),
                }
                base.enforce_cap();
            }
        }
        for (key, part) in &self.parts {
            let substituted = part.substitute(given, depth + 1);
            if base.collapsed || depth >= MAX_DEPTH {
                base.join(&substituted.flatten_whole());
            } else {
                let capped = substituted.capped(depth + 1);
                let before = base.parts.get(key).map_or(0, |existing| existing.nodes);
                let entry = base.parts.entry(key.clone()).or_default();
                entry.join(&capped);
                base.nodes = base
                    .nodes
                    .saturating_sub(before)
                    .saturating_add(entry.nodes);
                if base.nodes > MAX_NODES {
                    base = base.flatten_whole();
                }
            }
        }
        base.enforce_cap();
        base
    }
}

/// What the callers of a graph need of it.
#[derive(Default)]
struct Summary {
    /// The parameters (or specific paths within them) that a `ref` input can be given.
    named: PathSet,
    /// Those of them that a `ref` parameter is given, and not an ordinary input that the
    /// result of its node can name.
    referred: PathSet,
    /// Those of them that a `ref` result samples from a `ref` parameter.
    sampled: PathSet,
    /// Those that a `capture` can give as its value from behind such a node: see [`KEPT`].
    kept: PathSet,
    result: Carried,
    refused: Option<Refused>,
}

impl Summary {
    /// Joins `found` into `self`, returning whether anything grew. Keeping the join monotone
    /// guarantees convergence even when a [`Carried`] result collapses at [`MAX_NODES`] or a
    /// [`PathSet`] collapses at [`MAX_PARAM_PATHS`]. Of a refusal it counts that there is one,
    /// and not which use it is of.
    fn join(&mut self, found: Self) -> bool {
        let before_refused = self.refused.is_some();
        let before_result = self.result.clone();

        let mut changed = false;
        changed |= self.named.join(&found.named);
        changed |= self.referred.join(&found.referred);
        changed |= self.sampled.join(&found.sampled);
        changed |= self.kept.join(&found.kept);
        self.result.join(&found.result);
        if found.refused.is_some() {
            self.refused = found.refused;
        }

        changed || self.refused.is_some() != before_refused || self.result != before_result
    }

    /// How often the summary of a graph with so many input and output slots can grow: by each
    /// input path (exact, whole-subtree [`PathStep::All`], or collapsed parameter) in each of
    /// the four sets, by each node of the result (plus one collapse transition), and by a
    /// refusal.
    fn growths(input_slots: usize, output_slots: usize) -> usize {
        const SETS: usize = 4;
        const MARKS: usize = 5;
        let paths = input_slots.saturating_mul(3);
        let result = output_slots
            .saturating_add(1)
            .saturating_mul(paths.saturating_mul(2).saturating_add(MARKS + Lost::COUNT));
        SETS.saturating_mul(paths)
            .saturating_add(result)
            .saturating_add(1)
    }
}

/// The first refused use in each graph that has one.
#[derive(Debug, Default)]
pub(crate) struct Designations(BTreeMap<BodyId, Refused>);

impl Designations {
    /// Looks through all graphs of the program.
    pub(crate) fn of(lowered: &Lowered) -> Self {
        // Without such a node no designation is ever asked for.
        let refers = lowered.nodes.iter().any(|node| {
            node.output.as_ref().is_some_and(|output| output.reference)
                || node.inputs.iter().any(|input| input.reference)
        });
        if !refers {
            return Self::default();
        }
        let mut summaries: HashMap<BodyId, Summary> = HashMap::new();
        // What is known only grows, so each round but the last adds to some summary.
        let max_struct = max_concrete_struct_slots(lowered.program);
        let mut slot_memo = HashMap::new();
        let mut most: usize = 1;
        for (id, graph) in lowered.graphs.bodies() {
            let Ok(graph) = graph else { continue };
            let (inputs, output) = graph_slots(
                lowered,
                id,
                graph.graph.captures.inputs.len(),
                max_struct,
                &mut slot_memo,
            );
            most = most.saturating_add(Summary::growths(inputs, output));
        }
        let mut rounds = 0;
        loop {
            assert!(
                rounds < most,
                "internal error: what references lead to is not settled after {most} rounds"
            );
            rounds += 1;
            let mut changed = false;
            for (id, graph) in lowered.graphs.bodies() {
                let Ok(graph) = graph else { continue };
                let found = summary(lowered, &summaries, &graph.graph);
                let had = summaries.entry(id).or_default();
                changed |= had.join(found);
            }
            if !changed {
                break;
            }
        }
        let refused = summaries.into_iter();
        Self(
            refused
                .filter_map(|(id, summary)| Some((id, summary.refused?)))
                .collect(),
        )
    }

    /// The first refused use in the graph `id`.
    pub(crate) fn refused(&self, id: BodyId) -> Option<Refused> {
        self.0.get(&id).copied()
    }
}

/// Upper bound on structural slots in any concrete struct of `program`, for abstract struct
/// parameters that can receive a wider subtype.
fn max_concrete_struct_slots(program: &Program) -> usize {
    let mut best = 16;
    let mut seen = HashSet::new();
    let mut memo = HashMap::new();
    for (module, unit) in program.modules.iter().enumerate() {
        for (declaration, detail) in unit.details.iter().enumerate() {
            if let Detail::Struct(s) = detail {
                if s.generics.is_empty() {
                    let ty = Type::Named {
                        widths: None,
                        name: unit.declarations[declaration].name.clone(),
                        module,
                        declaration,
                        arguments: Vec::new(),
                        kind: NamedKind::Struct,
                    };
                    if !abstract_type(program, &ty) {
                        best = best.max(type_slots(program, &ty, 1, 0, &mut seen, &mut memo));
                    }
                } else {
                    best = best.max(s.members.len().saturating_add(1));
                }
            }
        }
    }
    best
}

/// Counts how many tracked tree slots a value of `ty` can have within [`MAX_DEPTH`].
/// Memoized by `(type, depth)` and short-circuited at `CAP` so wide shared struct graphs stay
/// linear in declarations rather than exponential in paths.
fn type_slots(
    program: &Program,
    ty: &Type,
    max_struct: usize,
    depth: usize,
    seen: &mut HashSet<String>,
    memo: &mut HashMap<(String, usize), usize>,
) -> usize {
    const CAP: usize = 4096;
    if depth >= MAX_DEPTH {
        return 1;
    }
    match ty {
        Type::Nullable(inner) => type_slots(program, inner, max_struct, depth, seen, memo),
        Type::Tuple(positions) => {
            let mut total = 1_usize;
            for part in positions {
                total = total
                    .saturating_add(type_slots(program, part, max_struct, depth + 1, seen, memo))
                    .min(CAP);
                if total == CAP {
                    break;
                }
            }
            total
        }
        Type::List { element, size } => {
            let each = type_slots(program, element, max_struct, depth + 1, seen, memo);
            if let Some(ConstantValue::Int(len)) = fixed_list_size(size.as_ref()).map(|c| &c.value)
                && let Ok(len) = usize::try_from(*len)
            {
                // Include one extra element slot for `PathStep::Any` / `Carried::any`.
                1_usize
                    .saturating_add(len.saturating_add(1).saturating_mul(each))
                    .min(CAP)
            } else {
                1_usize.saturating_add(each).min(CAP)
            }
        }
        Type::Named {
            kind: NamedKind::Struct,
            ..
        } => {
            if abstract_type(program, ty) {
                return max_struct;
            }
            let key = (ty.to_string(), depth);
            if let Some(&cached) = memo.get(&key) {
                return cached;
            }
            if !seen.insert(key.0.clone()) {
                return 1;
            }
            let mut total = 1_usize;
            if let Some(fields) = fields_of(program, ty) {
                for (_, field_ty) in fields {
                    total = total
                        .saturating_add(type_slots(
                            program,
                            &field_ty,
                            max_struct,
                            depth + 1,
                            seen,
                            memo,
                        ))
                        .min(CAP);
                    if total == CAP {
                        break;
                    }
                }
            }
            seen.remove(&key.0);
            memo.insert(key, total);
            total
        }
        Type::Scalar(Scalar::Any) | Type::Parameter { .. } => max_struct,
        _ => 1,
    }
}

/// Counts input and output slots for `id`, falling back to `fallback_inputs` where no
/// signature is present.
fn graph_slots(
    lowered: &Lowered,
    id: BodyId,
    fallback_inputs: usize,
    max_struct: usize,
    memo: &mut HashMap<(String, usize), usize>,
) -> (usize, usize) {
    let signature: Option<&Signature> = match id {
        BodyId::Declared((module, declaration)) => {
            match lowered.program.modules[module].details.get(declaration) {
                Some(Detail::Callable(signature)) => Some(signature),
                _ => None,
            }
        }
        BodyId::Instance(position) => lowered
            .instances
            .at(position)
            .map(|instance| &instance.signature),
    };
    let Some(signature) = signature else {
        return (fallback_inputs, 1);
    };
    let mut seen = HashSet::new();
    let inputs: usize = signature
        .parameters
        .iter()
        .map(|param| type_slots(lowered.program, &param.ty, max_struct, 0, &mut seen, memo))
        .fold(0_usize, usize::saturating_add)
        .max(fallback_inputs);
    let output = signature.result.as_ref().map_or(1, |ty| {
        type_slots(lowered.program, ty, max_struct, 0, &mut seen, memo)
    });
    (inputs, output)
}

/// What is known of `graph`, with what is known of the others so far.
fn summary(lowered: &Lowered, known: &HashMap<BodyId, Summary>, graph: &Graph) -> Summary {
    let mut pass = Pass {
        lowered,
        known,
        found: Summary::default(),
    };
    let inputs = graph.captures.inputs.iter();
    let given = inputs.map(|&local| (local, Carried::parameter(local)));
    pass.found.result = pass.graph(&graph.body, given.collect());
    pass.found
}

/// The connections of one run of steps, by the number of each.
type Temps = HashMap<u32, Carried>;

/// The connections of a graph's locals, and what it returns.
#[derive(Clone, Default, PartialEq)]
struct Frame {
    locals: BTreeMap<usize, Carried>,
    returned: Carried,
}

/// The walk of one graph, and of the anonymous ones in it.
struct Pass<'a> {
    lowered: &'a Lowered<'a>,
    known: &'a HashMap<BodyId, Summary>,
    found: Summary,
}

impl Pass<'_> {
    /// What a graph returns whose locals hold `locals` at first. What is assigned later in a
    /// loop can be read before, so it is walked until the locals stay as they are.
    fn graph(&mut self, body: &[Statement], locals: BTreeMap<usize, Carried>) -> Carried {
        let mut frame = Frame {
            locals,
            ..Frame::default()
        };
        loop {
            let before = frame.clone();
            self.statements(body, &[], &mut frame);
            if frame == before {
                return frame.returned;
            }
        }
    }

    /// The connections of the last statement, of which what holds `body` takes its value.
    fn statements(&mut self, body: &[Statement], inputs: &[Carried], frame: &mut Frame) -> Temps {
        let mut temps = Temps::new();
        for statement in body {
            temps.clear();
            for step in &statement.steps {
                self.step(step, inputs, &mut temps, frame);
            }
        }
        temps
    }

    /// A `ref` input takes `given`.
    fn name(&mut self, given: &Carried, at: Location) {
        let flat = given.flatten();
        self.found.named.join(&flat.parameters);
        if let Some(lost) = flat.lost {
            self.refuse((at, lost.what()));
        }
    }

    /// A `ref` parameter takes `given`.
    fn refer(&mut self, given: &Carried, at: Location) {
        let flat = given.flatten();
        self.found.referred.join(&flat.parameters);
        if flat.argument {
            self.refuse((at, REFERRED));
        }
    }

    /// A `ref` result samples a `ref` parameter given `given` (END-10, MAP-8).
    fn sample(&mut self, given: &Carried, at: Location) {
        let flat = given.flatten();
        self.found.sampled.join(&flat.parameters);
        self.found.sampled.join(&flat.missing_from);
        if flat.missing {
            self.refuse((at, SAMPLED_MISSING));
        }
    }

    /// A `capture` gives `given` as its value: check each leaf that crossed a copying boundary
    /// so an unrelated copied sibling does not taint a clean reference leaf.
    fn check_kept(&mut self, given: &Carried, at: Location) {
        if given.whole.copied {
            self.keep_info(&given.whole, at);
        }
        if let Some(any) = &given.any {
            self.check_kept(any, at);
        }
        for part in given.parts.values() {
            self.check_kept(part, at);
        }
    }

    fn keep_info(&mut self, given: &Info, at: Location) {
        self.found.kept.join(&given.parameters);
        if given.made {
            self.refuse((at, KEPT));
        }
    }

    /// A `capture` gives `given` as its value, from behind a node that does not say what it
    /// leads to.
    fn keep(&mut self, given: &Carried, at: Location) {
        let flat = given.flatten();
        self.keep_info(&flat, at);
    }

    fn refuse(&mut self, refused: Refused) {
        self.found.refused.get_or_insert(refused);
    }

    fn step(&mut self, step: &Step, inputs: &[Carried], temps: &mut Temps, frame: &mut Frame) {
        match step {
            Step::Wire(wire) => {
                let made = self.wired(&wire.what, wire.at, inputs, temps, frame);
                give(wire.gives.as_ref(), &made, temps, frame);
            }
            Step::KeyedMap(map) => {
                let given = member_inputs(self.lowered.program, map, inputs, temps, frame);
                let made = self.child(&map.child, &given).behind(Lost::Mapped);
                give(map.gives.as_ref(), &made, temps, frame);
            }
            Step::Reduction(fold) => {
                let mut items = taken(&fold.list.binding.from, inputs, temps, frame);
                if let Some(seed) = &fold.seed {
                    items.join(&taken(&seed.binding.from, inputs, temps, frame));
                }
                let captures = fold.captures.iter();
                let captures: Vec<_> = captures
                    .map(|binding| taken(&binding.from, inputs, temps, frame))
                    .collect();
                let made = self.folded(&fold.child, items, captures);
                give(Some(&fold.gives), &made, temps, frame);
            }
            Step::Selection(selection) => {
                let mut gives = vec![Carried::default(); selection.gives.len()];
                // CTRL-5. A branch can return, and then gives the result of the graph.
                let around = std::mem::take(&mut frame.returned);
                for branch in &selection.branches {
                    let last = self.statements(&branch.body.body, &[], frame);
                    for (made, source) in gives.iter_mut().zip(&branch.sources) {
                        made.join(&operand(source, &[], &last, frame));
                    }
                }
                let mut returns = selection.gives.iter();
                let returns = returns.any(|output| matches!(output, Output::Returned(_)));
                if returns || frame.returned != Carried::default() {
                    let returned = std::mem::take(&mut frame.returned);
                    frame.returned = returned.without(Lost::Selected);
                }
                frame.returned.join(&around);
                for (output, made) in selection.gives.iter().zip(gives) {
                    // CTRL-13. It leads to what the branch gives, also to an endpoint that is
                    // no reference.
                    give(Some(output), &made.without(Lost::Selected), temps, frame);
                }
            }
            Step::Each(each) => self.each(each, inputs, temps, frame),
            Step::Choice(choice) => {
                self.inside(&choice.on.inside, frame);
                for arm in &choice.arms {
                    let last = self.statements(&arm.body, &[], frame);
                    if let Some(from) = &arm.gives {
                        let made = operand(from, &[], &last, frame);
                        give(choice.gives.as_ref(), &made, temps, frame);
                    }
                }
            }
            Step::Block(block) => {
                let last = self.statements(&block.body, &[], frame);
                if let Some(from) = &block.from {
                    let made = operand(from, &[], &last, frame);
                    give(block.gives.as_ref(), &made, temps, frame);
                }
            }
            Step::Evaluate(evaluate) => self.inside(&evaluate.inside, frame),
            Step::Refused { .. } | Step::Reserve(_) | Step::Leave => {}
        }
    }

    /// The graphs in an ordinary value.
    fn inside(&mut self, inside: &[Inside], frame: &mut Frame) {
        for part in inside {
            self.statements(&part.body, &[], frame);
        }
    }

    /// CTRL-15. The passes of a loop, which are in the graph itself.
    fn each(&mut self, each: &Each, inputs: &[Carried], temps: &mut Temps, frame: &mut Frame) {
        match &each.over {
            Over::Positions { list, .. } | Over::Children { list, .. } => {
                let items = taken(list, inputs, temps, frame).any_element();
                for &name in &each.names {
                    frame.locals.entry(name).or_default().join(&items);
                }
            }
            Over::Range { lower, upper } => {
                self.inside(&lower.inside, frame);
                self.inside(&upper.inside, frame);
            }
            Over::Values(value) | Over::While(value) => self.inside(&value.inside, frame),
        }
        let last = self.statements(&each.pass, &[], frame);
        if let Some(entry) = &each.entry {
            let made = operand(&entry.from, &[], &last, frame);
            let result = if entry.count.is_some() {
                Carried::of_elements(made)
            } else {
                made.flatten_whole().behind(Lost::Copied)
            };
            give(Some(&entry.gives), &result, temps, frame);
        }
    }

    /// The result of the graph of a member, a step or a captured part.
    fn child(&mut self, child: &Graph, given: &[Carried]) -> Carried {
        let mut frame = Frame::default();
        self.statements(&child.body, given, &mut frame);
        frame.returned
    }

    /// RED-2. What a `reduce` gives that combines `items`, its seed among them, by `child`.
    fn folded(&mut self, child: &Graph, items: Carried, captures: Vec<Carried>) -> Carried {
        // The sides of a step are other members as these come and go.
        let items = items.without(Lost::Reduced).with_copied();
        let mut given = vec![items.clone(), items.clone()];
        given.extend(captures);
        let mut made = self.child(child, &given);
        made.join(&items);
        made
    }

    /// RED-9. The same of core's own fold over a list of a fixed size, which `call` is of.
    fn fixed_fold(
        &mut self,
        (fold, call): (&FixedFold, &Call),
        inputs: &[Carried],
        temps: &Temps,
        frame: &Frame,
    ) -> Carried {
        let mut items = argument(call, fold.items, inputs, temps, frame);
        if let Some(zero) = fold.zero {
            items.join(&argument(call, zero, inputs, temps, frame));
        }
        let captures = fold.captures.iter();
        let captures = captures.map(|binding| taken(&binding.from, inputs, temps, frame));
        let captures = captures.collect();
        self.folded(&fold.child, items, captures)
    }

    /// Applies a graph or fixed-map child summary's four reference checks to `given` at `at`.
    fn check_summary(&mut self, summary: &Summary, given: &[Carried], at: Location) {
        summary.named.for_each(|parameter, path| {
            if let Some(arg) = given.get(parameter) {
                self.name(&arg.project_path(path), at);
            }
        });
        summary.referred.for_each(|parameter, path| {
            if let Some(arg) = given.get(parameter) {
                self.refer(&arg.project_path(path), at);
            }
        });
        summary.sampled.for_each(|parameter, path| {
            if let Some(arg) = given.get(parameter) {
                self.sample(&arg.project_path(path), at);
            }
        });
        summary.kept.for_each(|parameter, path| {
            if let Some(arg) = given.get(parameter) {
                self.keep(&arg.project_path(path), at);
            }
        });
    }

    /// MAP-7. What core's own map over lists of a fixed size gives, which `call` is of. Its
    /// positions are wired in the graph around, so this is no boundary. The child is
    /// summarized once over symbolic slot parameters, then checked against every split element
    /// and substituted per position where split inputs carry exact known positions up to
    /// `EXACT_LIMIT` (128). Above that limit or for a symbolic list parameter, positions are
    /// conservatively merged through [`Carried::of_elements`], which can refuse a clean
    /// position beside a dirty sibling but never misses a refusal and stays O(1) in list size.
    fn fixed_map(
        &mut self,
        (map, call): (&FixedMap, &Call),
        at: Location,
        inputs: &[Carried],
        temps: &Temps,
        frame: &Frame,
    ) -> Carried {
        if map.count == 0 {
            return Carried::default();
        }
        let mut sub = Pass {
            lowered: self.lowered,
            known: self.known,
            found: Summary::default(),
        };
        let symbolic: Vec<_> = (0..map.inputs.len()).map(Carried::parameter).collect();
        sub.found.result = sub.child(&map.child, &symbolic);
        let child = sub.found;

        let sources: Vec<(bool, Carried)> = map
            .inputs
            .iter()
            .map(|input| match &input.source {
                FixedSource::Key => (false, Carried::default()),
                FixedSource::Split(from) => (true, argument(call, *from, inputs, temps, frame)),
                FixedSource::Whole(from) | FixedSource::Configured(from) => {
                    (false, argument(call, *from, inputs, temps, frame))
                }
                FixedSource::Captured(binding) => {
                    (false, taken(&binding.from, inputs, temps, frame))
                }
            })
            .collect();
        let given_any: Vec<Carried> = sources
            .iter()
            .map(|(split, arg)| {
                if *split {
                    arg.any_element()
                } else {
                    arg.clone()
                }
            })
            .collect();
        self.check_summary(&child, &given_any, at);
        if let Some(refused) = child.refused {
            self.refuse(refused);
        }

        const EXACT_LIMIT: usize = 128;
        let has_split = sources.iter().any(|(split, _)| *split);
        let all_splits_exact = has_split
            && map.count <= EXACT_LIMIT
            && sources.iter().all(|(split, arg)| {
                !*split
                    || (arg.whole == Info::default() && arg.any.is_none() && !arg.parts.is_empty())
            });
        if all_splits_exact {
            let mut made = Carried::default();
            let mut total = 1_usize;
            for pos in 0..map.count {
                let given_pos: Vec<Carried> = sources
                    .iter()
                    .map(|(split, arg)| {
                        if *split {
                            arg.project(PartKey::Index(pos))
                        } else {
                            arg.clone()
                        }
                    })
                    .collect();
                let elem = child.result.substitute(&given_pos, 1);
                total = total.saturating_add(elem.nodes);
                if total > MAX_NODES {
                    return Carried::of_elements(child.result.substitute(&given_any, 1));
                }
                made.parts.insert(PartKey::Index(pos), elem);
            }
            made.recount();
            made
        } else {
            Carried::of_elements(child.result.substitute(&given_any, 1))
        }
    }

    fn wired(
        &mut self,
        what: &Wired,
        at: Location,
        inputs: &[Carried],
        temps: &Temps,
        frame: &Frame,
    ) -> Carried {
        match what {
            Wired::Call { call, .. } => {
                let given = call.inputs.iter();
                let given: Vec<_> = given
                    .map(|input| taken(&input.from, inputs, temps, frame))
                    .collect();
                // The writer wires the child of such a call, and does not call core's body.
                if let Some(map) = &call.positions {
                    return self.fixed_map((map, call), at, inputs, temps, frame);
                }
                let fold = call.fold.as_deref();
                let mut made = fold.map_or_else(Carried::default, |fold| {
                    self.fixed_fold((fold, call), inputs, temps, frame)
                });
                // Core's body is called where the writer has no form of the fold.
                made.join(&self.call(call, &given, at));
                made
            }
            Wired::Capture { capture, .. } => {
                let given = capture.inputs.iter();
                let given: Vec<_> = given
                    .map(|input| taken(&input.from, inputs, temps, frame).with_argument())
                    .collect();
                let made = self.child(&capture.child, &given);
                self.check_kept(&made, at);
                made.behind(Lost::Captured)
            }
            Wired::Captured { error: true, .. } => Carried::default(),
            Wired::Captured { capture: of, .. } => operand(of, inputs, temps, frame),
            Wired::Alias { of, .. } => taken(of, inputs, temps, frame),
            // TYPE-14. A struct viewed as its parent stays the same `StructWire`; any other
            // view is given by a node of the engine.
            Wired::View { of, ty, .. } => {
                let of = taken(of, inputs, temps, frame);
                if matches!(
                    ty,
                    Type::Named {
                        kind: NamedKind::Struct,
                        ..
                    }
                ) {
                    of
                } else {
                    of.behind(Lost::Copied)
                }
            }
            // TYPE-10. A fixed list taken as an unsized list is copied by a node.
            Wired::Unsized { of, .. } => taken(of, inputs, temps, frame).behind(Lost::Copied),
            Wired::Struct { of, operation, .. } => match operation {
                StructOp::Proved => taken(of, inputs, temps, frame),
                StructOp::Cast | StructOp::LiftedCast => {
                    taken(of, inputs, temps, frame).behind(Lost::Copied)
                }
                StructOp::LiftedTest | StructOp::Test | StructOp::Presence(_) => Carried::default(),
            },
            // ERR-12. Any other read gives a value of its own.
            Wired::Read { of, reads, .. } => match reads.as_slice() {
                [read] if matches!(read.kind, ReadKind::Present) => {
                    taken(of, inputs, temps, frame).behind(Lost::Copied)
                }
                _ => Carried::default(),
            },
            Wired::Child { parent, of, by, .. } => {
                let of = taken(of, inputs, temps, frame);
                if matches!(parent, Type::Atomic(_)) {
                    return of.behind(Lost::Copied);
                }
                match &**by {
                    Selector::Payload { .. } => of,
                    Selector::Member { index, .. } => {
                        of.project(member_key(self.lowered.program, parent, *index))
                    }
                    Selector::At { index, .. } => {
                        if let Type::List { size, .. } = parent
                            && let Some(ConstantValue::Int(len)) =
                                fixed_list_size(size.as_ref()).map(|c| &c.value)
                            && let Ok(len) = usize::try_from(*len)
                        {
                            if let Some(Simple::Int(pos)) = index.simple()
                                && let Some(slot) = resolve_index(len, pos)
                            {
                                of.project(PartKey::Index(slot))
                            } else {
                                of.any_element()
                            }
                        } else {
                            of.flatten_whole()
                        }
                    }
                    // EXPR-7, TIME-10. The dictionary can be any, also one of a node here.
                    Selector::Followed {
                        by: Follow::Key(_), ..
                    } => {
                        let entry = of.with_chosen();
                        // END-10. The engine names a scalar entry (`Wiring::select`) and each
                        // scalar or nullable leaf of a composite entry (`Wiring::select_parts`).
                        if matches!(
                            Keyed::of(self.lowered.program, parent),
                            Some(Keyed::Dict(..))
                        ) || Entries::held(self.lowered.program, parent).is_some()
                        {
                            entry
                        } else {
                            entry.without(Lost::Chosen)
                        }
                    }
                    Selector::Followed { .. } | Selector::Entry { .. } => of.behind(Lost::Copied),
                }
            }
            Wired::Made { ty, parts, .. } => {
                // TYPE-5. Structs, tuples and fixed lists keep separate wires per part.
                let separate = matches!(ty, Type::Named { .. } | Type::Tuple(_))
                    || matches!(ty, Type::List { size, .. } if fixed_list_size(size.as_ref()).is_some());
                let mut made = Carried::default();
                if separate {
                    match &**parts {
                        Parts::Entries(entries) => {
                            made = made_parts(
                                entries,
                                |entry| entry,
                                |index, _| PartKey::Index(index),
                                inputs,
                                temps,
                                frame,
                            );
                        }
                        Parts::Members(members) => {
                            made = made_parts(
                                members,
                                |member| &member.from,
                                |_, member| member_key(self.lowered.program, ty, member.index),
                                inputs,
                                temps,
                                frame,
                            );
                        }
                        Parts::Replaced { place, part: from } => {
                            let value = taken(from, inputs, temps, frame);
                            if let Ok(place) = place {
                                let root = operand(&place.root, inputs, temps, frame);
                                if let Some(path) =
                                    replacement_path(self.lowered.program, place, ty)
                                {
                                    made = root.replace(&path, value, 0);
                                } else {
                                    made = root.flatten_whole();
                                    made.join(&value.flatten_whole());
                                }
                            } else {
                                made = value.flatten_whole();
                            }
                        }
                        Parts::Keyed(entries) => {
                            for (_, entry) in entries {
                                made.join(&taken(entry, inputs, temps, frame));
                            }
                        }
                        Parts::Compound { part: from, .. } => {
                            made.join(&taken(from, inputs, temps, frame));
                        }
                    }
                    made
                } else {
                    let mut part = |from: &Result<Operand, Unwritten>| {
                        made.join(&taken(from, inputs, temps, frame));
                    };
                    match &**parts {
                        Parts::Entries(entries) => entries.iter().for_each(&mut part),
                        Parts::Members(members) => {
                            members.iter().for_each(|member| part(&member.from));
                        }
                        Parts::Keyed(entries) => entries.iter().for_each(|(_, entry)| part(entry)),
                        Parts::Compound { part: from, .. } => part(from),
                        Parts::Replaced { place, part: from } => {
                            part(from);
                            if let Ok(place) = place {
                                made.join(&operand(&place.root, inputs, temps, frame));
                            }
                        }
                    }
                    made.behind(Lost::Copied)
                }
            }
            Wired::Lifted { .. }
            | Wired::Ask { .. }
            | Wired::Constant { .. }
            | Wired::Silent { .. } => Carried::default(),
        }
    }

    /// The result of a call that is given `given`, in the order of the parameters.
    fn call(&mut self, call: &Call, given: &[Carried], at: Location) -> Carried {
        if let Some(anonymous) = call.anonymous() {
            let Ok(anonymous) = anonymous else {
                return Carried::default();
            };
            let locals = given.iter().cloned().enumerate().collect();
            return self.graph(&anonymous.graph.graph.body, locals);
        }
        let Some((module, declaration)) = call.callee.declaration() else {
            return Carried::default();
        };
        let instance = call.instance;
        let suffix = instance.and_then(|position| self.lowered.instances.at(position));
        let suffix = suffix.map(|instance| instance.suffix.as_str());
        let nodes = self.lowered.nodes.declared((module, declaration), suffix);
        if let Some(node) = nodes.first() {
            let returns_ref = node.output.as_ref().is_some_and(|output| output.reference);
            let mut returns_missing = false;
            let mut returns_missing_from = PathSet::default();
            for input in &node.inputs {
                let Some(given) = given.get(input.local) else {
                    continue;
                };
                if input.reference {
                    self.name(given, at);
                    self.refer(given, at);
                }
                for made in node.designates.iter().filter(|m| m.local == input.local) {
                    let target = match &made.path {
                        FollowPath::Sample => {
                            self.sample(given, at);
                            given.clone()
                        }
                        FollowPath::Field(members) => {
                            if let Some(keys) = field_keys(self.lowered.program, &input.ty, members)
                            {
                                given.project_keys(&keys)
                            } else {
                                given.flatten_whole()
                            }
                        }
                        _ => given.clone(),
                    };
                    if !matches!(made.path, FollowPath::Sample) {
                        self.name(&target, at);
                    }
                    let flat = target.flatten();
                    returns_missing |= flat.missing;
                    returns_missing_from.join(&flat.parameters);
                    returns_missing_from.join(&flat.missing_from);
                }
            }
            return Carried::from_info(Info {
                made: returns_ref,
                missing: returns_ref && returns_missing,
                missing_from: if returns_ref {
                    returns_missing_from
                } else {
                    PathSet::default()
                },
                ..Info::default()
            });
        }
        let id = instance.map_or(BodyId::Declared((module, declaration)), BodyId::Instance);
        let Some(graph) = self.known.get(&id) else {
            return Carried::default();
        };
        self.check_summary(graph, given, at);
        // MAP-7, RED-9. The caller writes what core's own graphs do.
        if self.lowered.program.core() == Some(module)
            && let Some((_, what)) = graph.refused
        {
            self.refuse((at, what));
        }
        graph.result.substitute(given, 0)
    }
}

/// Builds a [`Carried`] composite from `items`, collapsing conservatively before cloning if
/// the combined materialized nodes would exceed [`MAX_NODES`].
fn made_parts<T>(
    items: &[T],
    from: impl Fn(&T) -> &Result<Operand, Unwritten>,
    key: impl Fn(usize, &T) -> PartKey,
    inputs: &[Carried],
    temps: &Temps,
    frame: &Frame,
) -> Carried {
    let mut total = 1_usize;
    for item in items {
        total = total.saturating_add(
            taken_ref(from(item), inputs, temps, frame).map_or(1, |part| part.nodes),
        );
        if total > MAX_NODES {
            let mut flat = Info::default();
            for item in items {
                if let Some(part) = taken_ref(from(item), inputs, temps, frame) {
                    flat.join(&part.flatten());
                }
            }
            return Carried::collapsed(flat.mark_all());
        }
    }
    let mut made = Carried::default();
    for (index, item) in items.iter().enumerate() {
        made.parts.insert(
            key(index, item),
            taken(from(item), inputs, temps, frame).capped(1),
        );
    }
    made.enforce_cap();
    made
}

/// Resolves a member `index` on `parent`: struct fields are keyed by name (TYPE-3, so a
/// subtype inheriting from multiple abstract parents aligns with each parent's field name),
/// and tuple or fixed-list positions by index.
fn member_key(program: &Program, parent: &Type, index: usize) -> PartKey {
    let base = match parent {
        Type::Nullable(inner) => inner.as_ref(),
        other => other,
    };
    if let Some(field) = field_of(program, base, index) {
        PartKey::Field(field.name.clone())
    } else {
        PartKey::Index(index)
    }
}

/// Resolves a node's `FollowPath::Field(members)` against `root_ty`, keying struct fields by
/// name (TYPE-3) and tuple positions by index.
fn field_keys(program: &Program, root_ty: &Type, members: &[usize]) -> Option<Vec<PartKey>> {
    let mut keys = Vec::with_capacity(members.len());
    let mut current = root_ty.clone();
    for &index in members {
        let base = match &current {
            Type::Nullable(inner) => inner.as_ref(),
            other => other,
        };
        if let Some(fields) = fields_of(program, base) {
            let (field, next_ty) = fields.get(index)?;
            keys.push(PartKey::Field(field.name.clone()));
            current = next_ty.clone();
        } else if let Type::Tuple(positions) = base {
            let next_ty = positions.get(index)?;
            keys.push(PartKey::Index(index));
            current = next_ty.clone();
        } else {
            return None;
        }
    }
    Some(keys)
}

/// EXPR-7. Resolves a constant index (possibly negative) within a fixed list of `len` elements.
fn resolve_index(len: usize, index: i64) -> Option<usize> {
    let slot = if index < 0 {
        i128::from(len as i64) + i128::from(index)
    } else {
        i128::from(index)
    };
    usize::try_from(slot).ok().filter(|&slot| slot < len)
}

/// Extracts a static path of field/position keys from a [`Replacement`], if every step is
/// statically known (struct field by name, tuple position, or constant fixed-list index).
fn replacement_path(
    program: &Program,
    place: &Replacement,
    root_ty: &Type,
) -> Option<Vec<PartKey>> {
    let mut path = Vec::new();
    let mut parent = root_ty;
    let mut levels = place.path.iter().map(|(_, ty)| ty);
    for position in place.positions() {
        match position {
            Position::Payload => {}
            Position::Member(index) => path.push(member_key(program, parent, *index)),
            Position::At(index) => {
                let Simple::Int(pos) = index.simple()? else {
                    return None;
                };
                let Type::List { size, .. } = parent else {
                    return None;
                };
                let ConstantValue::Int(len) = &fixed_list_size(size.as_ref())?.value else {
                    return None;
                };
                let len = usize::try_from(*len).ok()?;
                path.push(PartKey::Index(resolve_index(len, pos)?));
            }
            Position::Indexed { .. } => return None,
        }
        if let Some(next) = levels.next() {
            parent = next;
        }
    }
    Some(path)
}

/// Borrows what is known of `from`, if present.
fn operand_ref<'a>(
    from: &Operand,
    inputs: &'a [Carried],
    temps: &'a Temps,
    frame: &'a Frame,
) -> Option<&'a Carried> {
    match from {
        Operand::Local { local, .. } => frame.locals.get(local),
        Operand::Temp { name, .. } => temps.get(&name.0),
        Operand::Input { index, .. } => inputs.get(*index),
        _ => None,
    }
}

/// Borrows what is known of `from`, where lowering accepted it.
fn taken_ref<'a>(
    from: &Result<Operand, Unwritten>,
    inputs: &'a [Carried],
    temps: &'a Temps,
    frame: &'a Frame,
) -> Option<&'a Carried> {
    from.as_ref()
        .ok()
        .and_then(|op| operand_ref(op, inputs, temps, frame))
}

/// What is known of `from`, in a run of steps with `temps` of a graph that has `inputs`.
fn operand(from: &Operand, inputs: &[Carried], temps: &Temps, frame: &Frame) -> Carried {
    operand_ref(from, inputs, temps, frame)
        .cloned()
        .unwrap_or_default()
}

/// The same for one that lowering can have refused.
fn taken(
    from: &Result<Operand, Unwritten>,
    inputs: &[Carried],
    temps: &Temps,
    frame: &Frame,
) -> Carried {
    let from = from.as_ref();
    from.map_or_else(
        |_| Carried::default(),
        |from| operand(from, inputs, temps, frame),
    )
}

/// MAP-2. What each parameter of a member of `map` is given.
fn member_inputs(
    program: &Program,
    map: &KeyedMap,
    inputs: &[Carried],
    temps: &Temps,
    frame: &Frame,
) -> Vec<Carried> {
    let members = map.membership();
    let mut first = true;
    let given = map.inputs.iter().map(|input| match &input.source {
        MapSource::Key => Carried::default(),
        MapSource::Split(from) => {
            let entry = taken(&from.binding.from, inputs, temps, frame);
            // MAP-5, MAP-8. Whether each member has an entry here as long as it lives.
            let held = match members {
                Some(Membership::Only | Membership::Joined(Join::Inner)) => true,
                Some(Membership::Joined(Join::Left)) => first,
                Some(Membership::Given | Membership::Joined(Join::Outer)) | None => false,
            };
            first = false;
            if held {
                entry
            } else if Shape::entry(program, &input.ty).is_some() {
                // Composite split entries go through `OwnLeaf` (`Wiring::entry_parts`),
                // which does not track entry presence apart from value yet.
                entry.without(Lost::Missing)
            } else {
                // Scalar split entries track presence (`NamedLink::Split`); sampling one into
                // a `ref` result still does not expire on removal (`To::At`).
                entry.with_missing()
            }
        }
        MapSource::Whole(from) | MapSource::Configured(from) => {
            taken(&from.binding.from, inputs, temps, frame)
        }
        MapSource::Captured(from) => taken(from, inputs, temps, frame),
    });
    given.collect()
}

/// What is known of the argument of `call` at the source position `written`.
fn argument(
    call: &Call,
    written: usize,
    inputs: &[Carried],
    temps: &Temps,
    frame: &Frame,
) -> Carried {
    let mut given = call.inputs.iter();
    let given = given.find(|input| input.written == Some(written));
    given.map_or_else(Carried::default, |input| {
        taken(&input.from, inputs, temps, frame)
    })
}

/// The connection `made` goes where `gives` says.
fn give(gives: Option<&Output>, made: &Carried, temps: &mut Temps, frame: &mut Frame) {
    match gives {
        Some(Output::Var(local)) => frame.locals.entry(*local).or_default().join(made),
        Some(Output::Value { name, .. }) => temps.entry(name.0).or_default().join(made),
        Some(Output::Returned(_)) => frame.returned.join(made),
        None => {}
    }
}
