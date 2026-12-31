//! The resolved view of GEN-14 choices. Keep the builder's two-arm
//! store immutable. All later walks, including the cold type and phase
//! scans, see the same selected edges and written preorder. Unchanged
//! owners share their storage with the original.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use super::origin::{TokenRole, TokenSite};
use super::owner::ComparisonOrder;
use super::terms::{Head, Input, TermId, Use};
use super::{BodyStore, OriginId, OwnerBody, OwnerId, Site, Term, TermKey, sites::SiteIndex, walk};
use crate::Program;

/// Install the resolved view before semantic passes inspect the body.
pub fn select(program: &mut Program) -> Arc<BodyStore> {
    select_after(program, &[])
}

/// Install the selected owners of a fixed core prefix, then decide
/// GEN-14 choices in the remaining owners as usual.
pub fn select_after(program: &mut Program, prefix: &[Arc<OwnerBody>]) -> Arc<BodyStore> {
    // With no alternatives the builder already shared every owner. Avoid
    // copying the store and its headers just to reinstall identical Arcs.
    for (index, selected) in prefix.iter().enumerate() {
        if !Arc::ptr_eq(selected, &program.body_tree.owners[index]) {
            Arc::make_mut(&mut program.body_tree).owners[index] = Arc::clone(selected);
        }
    }
    for index in (prefix.len()..program.body_tree.owners.len()).rev() {
        let owner = OwnerId(index as u32);
        let original = program.body_tree.owner(owner);
        let child_changed = original
            .children
            .iter()
            .any(|&child| !program.body_tree.owner(child).order.is_empty());
        if original.comparisons.is_empty() && original.limited_choices.is_empty() && !child_changed
        {
            continue;
        }
        let Some(module) = program.module_of(owner) else {
            continue;
        };
        let mut body = original.clone();
        // Inner choices finish first, so the root of a selected arm
        // can itself be the result of an earlier selection.
        let choices = std::mem::take(&mut body.comparisons);
        let mut unresolved = HashSet::new();
        let mut spliced = HashMap::new();
        for term in &original.limited_choices {
            body.terms[term.index()] = Term::Gap {
                surviving: Vec::new(),
            };
        }
        for (term, _) in &choices {
            if body.limited_choices.contains(term) {
                continue;
            }
            let Some(decision) = module.decided.get(&TermKey::new(owner, *term)) else {
                continue;
            };
            if let Some((arms, entries)) = original.entry_choice(*term) {
                if decision.is_none() {
                    unresolved.insert(arms[0].at);
                }
                let entries = (*decision == Some(false)).then_some(entries);
                spliced.insert(*term, (arms[0].body, entries));
                continue;
            }
            let at = body.term_site(*term);
            let Term::Select { arms, .. } = body.term(*term) else {
                unreachable!()
            };
            // With no binding retain the surrounding expression. Only
            // the original application becomes a gap (UNIT-10).
            if decision.is_none() {
                unresolved.insert(arms[0].at);
            }
            // GEN-14c: the inner name may already have shortened this
            // application to a call followed by a comparison. Preserve
            // the constructor key only if that arm is still a call.
            if *decision == Some(true)
                && arms[0].at == at
                && arms[0].body.at == at
                && matches!(
                    body.term(arms[0].body.term),
                    Term::Apply {
                        head: Head::Callable(_),
                        ..
                    }
                )
            {
                // Keep the original application key for GEN-8 and
                // deferred replay (#1629), exposing only its one arm.
                if let Term::Select { arms, .. } = &mut body.terms[term.index()] {
                    arms.truncate(1);
                }
                continue;
            }
            let selected = arms[usize::from(*decision == Some(false))].body;
            body.terms[term.index()] = body.term(selected.term).clone();
            let site = body.term_site(selected.term);
            body.term_sites[term.index()] = if site == selected.at { at } else { site };
        }
        // Include selections moved up from arguments of the unresolved
        // application. The resolver deliberately skipped those inputs.
        if !unresolved.is_empty() {
            for (term, site) in body.terms.iter_mut().zip(&body.term_sites) {
                if unresolved.contains(site)
                    && matches!(term, Term::Apply { .. } | Term::Select { .. })
                {
                    *term = Term::Gap {
                        surviving: Vec::new(),
                    };
                }
            }
        }
        if !spliced.is_empty() {
            body.put_entries(&spliced);
        }
        let mut replacements = HashMap::new();
        for (term, order) in choices {
            if module.decided.get(&TermKey::new(owner, term)) == Some(&Some(false)) {
                replacements.insert(original.term_site(term), order);
            }
        }
        if !replacements.is_empty() {
            body.put_origins(replacements);
        }
        if child_changed && body.order.is_empty() {
            body.order = (0..body.primary)
                .map(|index| OriginId(index as u32))
                .collect();
        }
        if !body.order.is_empty() {
            body.index_selected(owner, &program.body_tree);
        }
        body.parents = walk::Parents::of(&body);
        Arc::make_mut(&mut program.body_tree).owners[index] = Arc::new(body);
    }
    Arc::clone(&program.body_tree)
}

impl OwnerBody {
    /// GEN-14: restore the constructor input or insert the complete
    /// comparison inputs, including their own labels, modes and sites.
    fn put_entries(&mut self, chosen: &HashMap<TermId, (Use, Option<&[Input]>)>) {
        for term in &mut self.terms {
            if let Term::Apply { inputs, .. } = term
                && inputs
                    .iter()
                    .any(|input| chosen.contains_key(&input.value.term))
            {
                for mut input in std::mem::take(inputs) {
                    match chosen.get(&input.value.term) {
                        Some((_, Some(entries))) => inputs.extend_from_slice(entries),
                        Some(&(value, None)) => {
                            input.value = value;
                            inputs.push(input);
                        }
                        None => inputs.push(input),
                    }
                }
            }
        }
    }

    /// GEN-14: stream the selected preorder once. The stack holds the
    /// remaining origins in reverse order so replacing a subtree never
    /// moves later siblings. Count visits to origins and merged tokens
    /// for the growth regression.
    fn put_origins(&mut self, mut replacements: HashMap<OriginId, ComparisonOrder>) -> usize {
        let mut pending: Vec<_> = (0..self.primary as u32).rev().map(OriginId).collect();
        let mut ancestors = Vec::new();
        let mut commas: HashMap<OriginId, Vec<(TokenRole, TokenSite)>> = HashMap::new();
        let mut slots = HashMap::new();
        let mut visits = 0;
        while let Some(id) = pending.pop() {
            visits += 1;
            let span = self.origin(id).span;
            while let Some(&parent) = ancestors.last() {
                let outer = self.origin(parent).span;
                if outer.start <= span.start && span.end <= outer.end {
                    break;
                }
                ancestors.pop();
            }
            let slot = slots.remove(&id).unwrap_or(id);
            if let Some(order) = replacements.remove(&id) {
                let count = self.origin(id).written_node_count as usize;
                pending.truncate(pending.len() - (count - 1));
                pending.extend(order.ids().rev());
                if order.separators.is_empty() {
                    // The enclosing expression keeps its ID on incoming
                    // edges, even if the new root is itself replaced.
                    slots.insert(*pending.last().expect("comparison root"), slot);
                } else {
                    let list = *ancestors.last().expect("the entry's list");
                    commas.entry(list).or_default().extend(order.separators);
                }
                continue;
            }
            if slot != id {
                self.origins[slot.index()] = self.origin(id).clone();
                if let Some(args) = self.origin(slot).arguments {
                    self.origins[args.index()].application = Some(slot);
                }
            }
            self.order.push(slot);
            ancestors.push(slot);
        }
        debug_assert!(replacements.is_empty());
        // Both streams already follow source order. Merge once per list.
        for (list, extra) in commas {
            let tokens = &mut self.origins[list.index()].tokens;
            visits += tokens.len() + extra.len();
            let mut old = std::mem::take(tokens).into_iter().peekable();
            for comma in extra {
                while let Some(token) = old.next_if(|(_, t)| t.span.start < comma.1.span.start) {
                    tokens.push(token);
                }
                tokens.push(comma);
            }
            tokens.extend(old);
        }
        visits
    }

    /// Recount the chosen preorder and index its sites. A common name
    /// may now be a value reference instead of a type or callee.
    fn index_selected(&mut self, owner: OwnerId, store: &BodyStore) {
        let mut order = self.origin(self.at).source_order;
        let mut ancestors: Vec<OriginId> = Vec::new();
        let mut sites = Vec::new();
        // A helper has its own table. Count its subtree at the point
        // where it interrupts this owner's preorder.
        let mut children = self.children.iter().map(|&id| store.owner(id)).peekable();
        let mut own = self.order.iter().copied().peekable();
        while own.peek().is_some() || children.peek().is_some() {
            let child = children.next_if(|child| {
                own.peek()
                    .is_none_or(|&id| child.span().start < self.origin(id).span.start)
            });
            let span =
                child.map_or_else(|| self.origin(*own.peek().unwrap()).span, OwnerBody::span);
            while let Some(&parent) = ancestors.last() {
                let outer = self.origin(parent);
                if span.end <= outer.span.end && span.start >= outer.span.start {
                    break;
                }
                self.origins[parent.index()].written_node_count = order - outer.source_order;
                ancestors.pop();
            }
            if let Some(child) = child {
                sites.extend(child.sites.entries());
                order += child.origin(child.at).written_node_count;
                continue;
            }
            let id = own.next().unwrap();
            // A shared operand may have moved into or out of the
            // first arrow or statement scope (FN-10).
            let scope = ancestors
                .last()
                .and_then(|&parent| self.origin(parent).enclosing_scope)
                .filter(|&scope| scope != self.at)
                .or_else(|| self.origin(id).form.is_scope().then_some(id))
                .unwrap_or(self.at);
            self.origins[id.index()].enclosing_scope = Some(scope);
            self.origins[id.index()].source_order = order;
            ancestors.push(id);
            sites.push((span, order, Site { owner, origin: id }));
            order += 1;
            // TYPE-18: the qualified path below a comparison
            // name shares its Ref, but is not its expression site.
            if let Some(used) = self.use_at(id)
                && used.at == id
                && self.comparison_origin(id)
                && self.origin(id).wrapped.is_none()
            {
                // GEN-14: an application inside the comparison shares its
                // callee's Ref with the dropped reading. An unqualified
                // callee is made at the application itself.
                let name = match self.term(used.term) {
                    Term::Ref(_) => Some(used),
                    _ => walk::callee(self, used)
                        .map(|(_, callee)| callee)
                        .filter(|callee| {
                            callee.at == id && matches!(self.term(callee.term), Term::Ref(_))
                        }),
                };
                if let Some(name) = name {
                    self.term_sites[name.term.index()] = id;
                }
            }
        }
        for parent in ancestors {
            self.origins[parent.index()].written_node_count =
                order - self.origin(parent).source_order;
        }
        self.sites = SiteIndex::new(store.files[self.key.file as usize].file, sites);
    }
}

/// GEN-14: each extra comparison visits the same number of origins
/// and tokens in a short list and a long one (#2198).
#[test]
fn selecting_independent_entries_costs_their_sum() {
    use super::test_inputs::store;

    let visits = |count: usize| {
        let runs = vec!["a<b,c>(d)"; count].join(",");
        let text = format!("module m\nconst fn read() -> bool => [{runs}]\n");
        let store = store(&text);
        let mut body = (*store.owners[0]).clone();
        let choices = std::mem::take(&mut body.comparisons);
        assert_eq!(choices.len(), count);
        let replacements = choices
            .into_iter()
            .map(|(term, order)| (body.term_site(term), order))
            .collect();
        let visits = body.put_origins(replacements);
        let commas: Vec<_> = body
            .order
            .iter()
            .flat_map(|&id| &body.origin(id).tokens)
            .filter(|(role, _)| *role == TokenRole::Comma)
            .map(|(_, token)| token.span.start as usize)
            .collect();
        let expected: Vec<_> = text.match_indices(',').map(|(at, _)| at).collect();
        assert_eq!(commas, expected);
        visits
    };
    assert_eq!(visits(11) - visits(10), visits(201) - visits(200));
}
