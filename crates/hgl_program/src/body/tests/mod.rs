//! Goldens and checks of the body tree (#1437).
//!
//! Each fixture under `goldens/` is built alone and printed in the full
//! view; the text must equal its `.txt` golden. Set `HGL_BLESS=1` to
//! rewrite the goldens after a deliberate change, and review the diff.

use std::sync::Arc;

use hgl_diagnostics::{Diagnostics, Location};
use hgl_lexer::lex;
use hgl_parser::{Entry, Limits, SyntaxKind, parse};
use hgl_source::{SourceMap, Span};

use super::dump::{View, store as dump_store};
use super::origin::WrittenForm;
use super::owner::{OwnerBody, OwnerRole};
use super::terms::{
    Head, Input, Match, Operand, Primitive, ReadMode, Role, StaticChoice, Term, TypeConstructor,
};
use super::test_inputs::{built, parsed, store};
use super::{build, verify};
use crate::ParsedFile;

/// The fixtures, each `goldens/NAME.hgl` with its golden `goldens/NAME.txt`.
const GOLDENS: [(&str, &str); 10] = [
    (
        "worked_example",
        include_str!("../goldens/worked_example.hgl"),
    ),
    ("declarations", include_str!("../goldens/declarations.hgl")),
    ("expressions", include_str!("../goldens/expressions.hgl")),
    ("statements", include_str!("../goldens/statements.hgl")),
    ("types", include_str!("../goldens/types.hgl")),
    ("application", include_str!("../goldens/application.hgl")),
    ("recovery", include_str!("../goldens/recovery.hgl")),
    (
        "documentation",
        include_str!("../goldens/documentation.hgl"),
    ),
    ("services", include_str!("../goldens/services.hgl")),
    ("keys", include_str!("../goldens/keys.hgl")),
];

/// #1492: a node's children are asked of once each, and those not yet taken
/// come in order. `Kids::all` is this over the child nodes.
#[test]
fn children_are_collected_in_one_pass() {
    let children: Vec<usize> = (0..200).collect();
    let mut taken = vec![false; children.len()];
    taken[4] = true;
    let asked = std::cell::Cell::new(0);
    let even = build::take_all(&children, &mut taken, |child| {
        asked.set(asked.get() + 1);
        child % 2 == 0
    });
    assert_eq!(asked.get(), children.len() - 1);
    assert_eq!(even.len(), 99);
    assert!(even.is_sorted() && !even.contains(&4));
    for (child, taken) in children.iter().zip(taken) {
        assert_eq!(taken, child % 2 == 0, "{child}");
    }
}

fn golden_path(name: &str) -> std::path::PathBuf {
    hgl_test_paths::path!("CARGO_MANIFEST_DIR")
        .join("src/body/goldens")
        .join(format!("{name}.txt"))
}

#[test]
fn key_parts_keep_their_paths_and_the_actual_type_separate() {
    let (_, store) =
        built("module m\nfn f(xs: set<Leg with key {type, .what.id, .type}>) -> i64 => 0\n");
    let parts: Vec<_> = store.owners[0]
        .terms
        .iter()
        .filter_map(|term| match term {
            Term::Atom(super::terms::Literal::KeyPart(path, _)) => Some(path.as_ref()),
            _ => None,
        })
        .collect();
    assert_eq!(parts, ["type", ".what.id", ".type"]);
    assert!(super::clean::faults(&store).is_empty());
}

#[test]
fn every_fixture_prints_its_golden() {
    let bless = std::env::var_os("HGL_BLESS").is_some();
    let mut stale = Vec::new();
    for (name, text) in GOLDENS {
        let (_, built) = built(text);
        let printed = dump_store(&built, View::Full);
        let path = golden_path(name);
        if bless {
            std::fs::write(&path, &printed).expect("the golden is written");
            continue;
        }
        let golden = std::fs::read_to_string(&path).unwrap_or_default();
        if golden != printed {
            stale.push(name);
        }
    }
    assert!(
        stale.is_empty(),
        "goldens differ, rebuild with HGL_BLESS=1 and review: {stale:?}"
    );
}

#[test]
fn every_node_kind_has_one_tag() {
    // `SyntaxKind::ALL` lists the token kinds, `Eof`, then the node kinds.
    let nodes = SyntaxKind::ALL
        .iter()
        .skip_while(|kind| **kind != SyntaxKind::Eof)
        .skip(1);
    let mut tags = Vec::new();
    for kind in nodes {
        if *kind == SyntaxKind::Literal {
            continue;
        }
        let tag = WrittenForm::of_kind(*kind)
            .unwrap_or_else(|| panic!("node kind {kind:?} has no WrittenForm tag"));
        tags.push(tag);
    }
    let count = tags.len();
    tags.sort();
    tags.dedup();
    assert_eq!(tags.len(), count, "each node kind has a tag of its own");
    // The run item and store item do not collide with `RunExpr`'s tag.
    assert_eq!(
        WrittenForm::of_kind(SyntaxKind::RunStmt),
        Some(WrittenForm::RunItem)
    );
    assert_eq!(
        WrittenForm::of_kind(SyntaxKind::StoreStmt),
        Some(WrittenForm::StoreItem)
    );
    assert_eq!(
        WrittenForm::of_kind(SyntaxKind::RunExpr),
        Some(WrittenForm::Run)
    );
}

#[test]
fn every_tag_has_a_golden() {
    let goldens: String = GOLDENS
        .iter()
        .map(|(name, _)| std::fs::read_to_string(golden_path(name)).unwrap_or_default())
        .collect();
    let missing: Vec<&str> = WrittenForm::ALL
        .iter()
        .map(|tag| tag.name())
        .filter(|name| {
            !goldens.contains(&format!(" {name}@")) && !goldens.contains(&format!("({name}@"))
        })
        .collect();
    assert!(missing.is_empty(), "tags no golden prints: {missing:?}");
}

#[test]
fn the_worked_example_lowers_as_the_design_prints_it() {
    let (_, built) = built(GOLDENS[0].1);
    let printed = dump_store(&built, View::Compact);
    let owner = printed
        .split_once("owner o0")
        .map(|(_, owner)| format!("owner o0{owner}"))
        .expect("the owner");
    // The design's golden, with the owner's role and modifier, and the
    // tuple's parentheses, which the compact view prints as delimiters.
    let expected = "\
owner o0 demo.apply function file=0 FnDecl@12..86/20 name=\"apply\"@21..26 modifier=\"const\"@12..17
  param[0] \"f\"@27..28 type=n0
  result=n3 body=n4
n0 Apply type(Function) FunctionType@30..57/6 mode=const
  param \"value\"@39..44 -> n1   result -> n2
n1 Ref builtin(i64) ScalarType@46..49/1
n2 Ref builtin(i64) ScalarType@54..57/1
n3 Ref builtin(i64) ScalarType@62..65/1
n4 Region ArrowBody@66..86/9 arrow=\"=>\"@66..68 steps=[] tail=n5
n5 Apply callable(n6) Call@69..86/8
  labelled \"value\"@71..76 -> n7 Arg@71..85/5
n6 Ref lexical(f) Name@69..70/1
n7 Apply identity(getitem_) Index@78..85/4 open=\"[\"@82..83 close=\"]\"@84..85
  base -> n8   key -> n10
n8 Apply aggregate(product) Tuple@78..82/2 open=\"(\"@78..79 comma=\",\"@80..81 close=\")\"@81..82
  positional -> n9
n9 Atom integer(\"1\") Integer@79..80/1
n10 Atom integer(\"0\") Integer@83..84/1
";
    assert_eq!(owner, expected);
}

#[test]
fn an_undecided_run_is_a_static_selection_with_every_recorded_site() {
    // GEN-14: `a<b, c>(d)` reads as a construction and as comparisons.
    // In `g(a<b, c>(d))` both readings parse: the comparisons give `g`
    // two arguments. The choice stands on that entry alone (#2198).
    let text = "module m\nconst fn f() -> bool => g(a<b, c>(d))\n";
    let (_, built) = built(text);
    let start = text.find("a<").expect("the run") as u32;
    let body = &built.owners[0];
    let select = body
        .terms
        .iter()
        .find_map(|term| match term {
            Term::Select {
                subject: None,
                arms,
            } => Some(arms),
            _ => None,
        })
        .expect("a static selection");
    assert_eq!(select.len(), 2);
    let Match::Static(StaticChoice::Constructor { guard, .. }) = select[0].test else {
        panic!("missing guard")
    };
    assert_eq!(body.origin(select[0].at).span, Span::new(start, start + 10));
    assert_eq!(select[1].test, Match::Static(StaticChoice::Comparison));
    let Term::Apply {
        head: Head::Callable(callee),
        ..
    } = body.term(select[0].body.term)
    else {
        panic!("the construction is the entry")
    };
    assert_eq!(callee.term, guard.term);
    let Term::Apply {
        head: Head::Primitive(Primitive::Entries),
        inputs: two,
    } = body.term(select[1].body.term)
    else {
        panic!("the comparisons are entries of the list")
    };
    assert_eq!(two.len(), 2);
    let Term::Apply { inputs, .. } = body.term(two[0].value.term) else {
        panic!("comparison")
    };
    assert_eq!(inputs[0].value.term, guard.term);
    let [(_, order)] = body.comparisons.as_slice() else {
        panic!("one choice")
    };
    assert_eq!(
        order
            .separators
            .iter()
            .map(|(_, token)| token.text.as_ref())
            .collect::<Vec<_>>(),
        [","]
    );
}

#[test]
fn a_group_and_its_operand_are_one_term_at_two_origins() {
    // EXPR-1: `(x)` reuses its operand; the group's origin links to it.
    let (_, built) = built("module m\nconst fn f(x: i64) -> i64 => (x)\n");
    let body = &built.owners[0];
    let Term::Region {
        tail: Some(tail), ..
    } = &body.terms[body.roots.last().expect("a body").1.term.index()]
    else {
        panic!("an arrow region");
    };
    let group = body.origin(tail.at);
    assert_eq!(group.form, WrittenForm::Paren);
    let inner = group.wrapped.expect("the group wraps its operand");
    assert_eq!(body.origin(inner).form, WrittenForm::Name);
    assert_eq!(body.term_sites[tail.term.index()], inner);
}

#[test]
fn a_compound_update_reads_its_place_once() {
    // EXPR-15: `x += 1` is `store` of `add_` over one place term.
    let (_, built) =
        built("module m\nconst fn f() -> i64 {\n    var x = 1\n    x += 1\n    return x\n}\n");
    let body = &built.owners[0];
    let (place, value) = body
        .terms
        .iter()
        .find_map(|term| match term {
            Term::Apply {
                head: Head::Primitive(Primitive::Store),
                inputs,
            } => Some((inputs[0].value, inputs[1].value)),
            _ => None,
        })
        .expect("a store");
    let Term::Apply {
        head: Head::Identity(super::terms::CoreName::Binary(super::operators::BinaryOperator::Add)),
        inputs,
    } = &body.terms[value.term.index()]
    else {
        panic!("the update applies add_");
    };
    assert_eq!(inputs[0].role, Role::Operand(Operand::Left));
    assert_eq!(inputs[0].value.term, place.term, "one place term");
    assert_eq!(body.origin(value.at).form, WrittenForm::Assign);
}

#[test]
fn the_site_index_answers_as_a_preorder_scan_for_equal_spans_and_misses() {
    // An expression statement and its call cover the same bytes: the
    // outermost, the statement, answers, as a preorder scan finds it.
    let text = "module m\ntest t {\n    f(x)\n}\n";
    let (files, built) = built(text);
    let body = &built.owners[0];
    let file = files[0].file;
    let call = Span::new(22, 26);
    let site = body.sites.at(Location::new(file, call)).expect("a site");
    assert_eq!(body.origin(site.origin).form, WrittenForm::Expr);
    let all: Vec<WrittenForm> = body
        .sites
        .all_at(call)
        .map(|site| body.origin(site.origin).form)
        .collect();
    assert_eq!(all, [WrittenForm::Expr, WrittenForm::Call]);
    assert_eq!(body.origin(site.origin).span, call);
    // No node covers exactly `(x`.
    assert_eq!(body.sites.at(Location::new(file, Span::new(23, 25))), None);
}

#[test]
fn a_test_indexes_its_helpers_as_a_scan_of_the_test_does() {
    // TST-1: a helper is an owner of its own, written inside the test.
    let text = "module m\ntest t {\n    fn h() -> i64 => 1\n    assert h() == 1\n}\n";
    let (files, built) = built(text);
    let store = &built;
    assert_eq!(store.owners.len(), 2);
    let test = &store.owners[0];
    let helper = &store.owners[1];
    assert_eq!(test.declaration.role, OwnerRole::Test);
    assert_eq!(helper.key.parent, Some(super::owner::OwnerId(0)));
    assert_eq!(test.children, [super::owner::OwnerId(1)]);
    // The helper's literal `1`, found from the test's index.
    let one = Span::new(39, 40);
    let site = test
        .sites
        .at(Location::new(files[0].file, one))
        .expect("the helper's literal");
    assert_eq!(site.owner, super::owner::OwnerId(1));
    assert_eq!(helper.origin(site.origin).form, WrittenForm::Integer);
}

#[test]
fn a_documentation_example_is_an_owner_in_the_original_comment() {
    let (files, built) = built(GOLDENS[7].1);
    let store = &built;
    let example = store.files[0].examples[0];
    let body = &store.owners[example.index()];
    assert_eq!(body.declaration.role, OwnerRole::Example);
    assert_eq!(body.key.parent, Some(store.files[0].items[0]));
    // The file's first example, its comment's first fence.
    assert_eq!(body.key.ordinal, 0);
    assert!(body.key.example);
    assert_eq!(store.files[0].example_targets[0].1.position, 1);
    // Its literal `2` is at its place in the comment.
    let text = GOLDENS[7].1;
    let two = text.find("=> 2").expect("the helper") as u32 + 3;
    assert!(store.owners.iter().any(|owner| {
        owner
            .sites
            .at(Location::new(files[0].file, Span::new(two, two + 1)))
            .is_some()
    }));
    assert!(store.files[0].fence_root.is_some());
    // The comment is a token of the declaration: a scan of it finds
    // no node of the example, and neither does its index.
    let documented = &store.owners[body.key.parent.expect("a parent").index()];
    assert!(documented.children.is_empty());
    let example_span = body.span();
    assert_eq!(
        documented
            .sites
            .at(Location::new(files[0].file, example_span)),
        None
    );
}

#[test]
fn recovery_keeps_missing_children_and_readable_siblings() {
    let (_, built) = built(GOLDENS[6].1);
    let forms: Vec<WrittenForm> = built
        .owners
        .iter()
        .flat_map(|owner| owner.origins.iter().map(|origin| origin.form))
        .collect();
    assert!(forms.contains(&WrittenForm::Missing));
    assert!(forms.contains(&WrittenForm::Error));
    assert!(forms.contains(&WrittenForm::Recovered));
    let body = &built.owners[0];
    let missing = body
        .origins
        .iter()
        .find(|origin| origin.form == WrittenForm::Missing)
        .expect("a missing operand");
    assert!(missing.span.is_empty());
    assert_eq!(missing.written_node_count, 0);
}

/// CTRL-1: in a recovered `if flag else { value }` the block follows `else`,
/// so it is the default arm; the true arm is the missing one (#1489).
#[test]
fn a_recovered_conditional_keeps_its_block_in_the_else_arm() {
    let text = "module demo\nconst fn f(flag: bool) -> i64 => if flag else { 1 }\n";
    let (_, built) = built(text);
    let body = &built.owners[0];
    let arms = body
        .terms
        .iter()
        .find_map(|term| match term {
            Term::Select {
                subject: None,
                arms,
            } if matches!(arms[0].test, Match::Boolean(_)) => Some(arms),
            _ => None,
        })
        .expect("the conditional");
    assert_eq!(arms.len(), 2);
    assert_eq!(arms[1].test, Match::Default);
    assert_eq!(body.origin(arms[0].body.at).form, WrittenForm::Missing);
    assert_ne!(body.origin(arms[1].body.at).form, WrittenForm::Missing);
    let else_word = text.find("else").expect("else") as u32;
    assert_eq!(body.origin(arms[0].body.at).span, Span::empty(else_word));
    assert!(body.origin(arms[1].body.at).span.start > else_word);
}

/// CTRL-1: in a recovered `if else if flag { 1 } else { 2 }` the nested
/// selection follows the outer `else`, so it is the default arm; the outer
/// condition and true arm are missing (#1489).
#[test]
fn a_recovered_else_if_keeps_its_selection_in_the_else_arm() {
    let text = "module demo\nconst fn f(flag: bool) -> i64 => if else if flag { 1 } else { 2 }\n";
    let (_, built) = built(text);
    let body = &built.owners[0];
    let outer_else = text.find("else").expect("else") as u32;
    let arms = body
        .terms
        .iter()
        .find_map(|term| match term {
            Term::Select {
                subject: None,
                arms,
            } if matches!(arms[0].test, Match::Boolean(use_)
                if body.origin(use_.at).form == WrittenForm::Missing) =>
            {
                Some(arms)
            }
            _ => None,
        })
        .expect("the outer conditional");
    assert_eq!(arms.len(), 2);
    assert_eq!(arms[1].test, Match::Default);
    assert_eq!(body.origin(arms[0].body.at).form, WrittenForm::Missing);
    assert_eq!(body.origin(arms[0].body.at).span, Span::empty(outer_else));
    let Term::Select { arms: inner, .. } = body.term(arms[1].body.term) else {
        panic!("the default arm is the nested selection")
    };
    assert_eq!(inner.len(), 2);
    assert!(matches!(inner[0].test, Match::Boolean(_)));
    assert!(body.origin(arms[1].body.at).span.start > outer_else);
}

/// The inputs of the first type constructor `wanted` the owner's terms apply.
fn constructed_inputs(body: &OwnerBody, wanted: fn(TypeConstructor) -> bool) -> &[Input] {
    body.terms
        .iter()
        .find_map(|term| match term {
            Term::Apply {
                head: Head::Primitive(Primitive::Type(constructor)),
                inputs,
            } if wanted(*constructor) => Some(inputs.as_slice()),
            _ => None,
        })
        .expect("the type constructor")
}

/// GEN-17, GEN-10: a function type's valid pack input keeps its pack as the
/// input's value and its written bound on the input, not in a recovery gap
/// (#1488).
#[test]
fn a_function_type_pack_keeps_its_bound_on_the_input() {
    let text = "module m\noperator pass<R, ...Ps>(f: fn(fixed: i64, ...{Ps}{1:*}) -> R) -> R\n";
    let (_, built) = built(text);
    let body = &built.owners[0];
    let inputs = constructed_inputs(body, |kind| matches!(kind, TypeConstructor::Function(_)));
    let params: Vec<&Input> = inputs
        .iter()
        .filter(|input| matches!(input.role, Role::Param(..)))
        .collect();
    assert_eq!(params.len(), 2);
    let pack = params[1];
    // The edge is the pack itself; no recovered gap stands between.
    let Term::Apply {
        head: Head::Primitive(Primitive::Type(TypeConstructor::Pack)),
        ..
    } = body.term(pack.value.term)
    else {
        panic!("the pack input's value is the pack")
    };
    assert_ne!(body.origin(pack.value.at).form, WrittenForm::Recovered);
    let Role::Param(None, Some(bound)) = pack.role else {
        panic!("the pack input carries its written bound: {:?}", pack.role)
    };
    let start = text.find("{1:*}").expect("the bound") as u32;
    assert_eq!(body.origin(bound).form, WrittenForm::Cardinality);
    assert_eq!(body.origin(bound).span, Span::new(start, start + 5));
    // The fixed input has no bound.
    assert!(matches!(params[0].role, Role::Param(Some(_), None)));
}

/// TYPE-9, ERR-9: a missing operand of a fixed-arity constructor keeps its
/// slot, so a surviving operand stays in its own (#1490). `tuple<>` is valid
/// and has no operand.
#[test]
fn a_missing_type_operand_keeps_the_surviving_operand_in_its_slot() {
    let dict = |text: &str| {
        let (_, built) = built(text);
        let body = built.owners[0].clone();
        let inputs = constructed_inputs(&body, |kind| kind == TypeConstructor::Dict).to_vec();
        (body, inputs)
    };
    let first = "module m\nconst fn f(x: dict<, i64>) -> i64 => 0\n";
    let (body, inputs) = dict(first);
    assert_eq!(inputs.len(), 2);
    let after_open = first.find('<').expect("the bracket") as u32 + 1;
    assert_eq!(body.origin(inputs[0].value.at).form, WrittenForm::Missing);
    assert_eq!(
        body.origin(inputs[0].value.at).span,
        Span::empty(after_open)
    );
    let value = first.find("i64>").expect("the value") as u32;
    assert_eq!(
        body.origin(inputs[1].value.at).span,
        Span::new(value, value + 3)
    );
    assert!(inputs.iter().all(|input| input.mode == ReadMode::Type));

    let last = "module m\nconst fn f(x: dict<i64, >) -> i64 => 0\n";
    let (body, inputs) = dict(last);
    assert_eq!(inputs.len(), 2);
    let key = last.find("i64,").expect("the key") as u32;
    assert_eq!(
        body.origin(inputs[0].value.at).span,
        Span::new(key, key + 3)
    );
    assert_eq!(body.origin(inputs[1].value.at).form, WrittenForm::Missing);
    assert_eq!(body.origin(inputs[1].value.at).span, Span::empty(key + 4));

    // Control: the written operands, and an empty tuple.
    let (body, inputs) = dict("module m\nconst fn f(x: dict<str, i64>) -> i64 => 0\n");
    assert!(
        inputs
            .iter()
            .all(|input| body.origin(input.value.at).form != WrittenForm::Missing)
    );
    let (_, built) = built("module m\nconst fn f(x: tuple<>) -> i64 => 0\n");
    let body = &built.owners[0];
    assert!(constructed_inputs(body, |kind| kind == TypeConstructor::Tuple).is_empty());
}

/// ERR-9: a constructor has one edge for each grammar slot. A node the parser
/// could not place, or a second one in a slot, is no edge (#1490).
#[test]
fn a_stray_child_fills_no_type_slot() {
    let edges = |text: &str, wanted: fn(TypeConstructor) -> bool| {
        let (_, built) = built(text);
        let body = built.owners[0].clone();
        let forms: Vec<WrittenForm> = constructed_inputs(&body, wanted)
            .iter()
            .map(|input| body.origin(input.value.at).form)
            .collect();
        forms
    };
    // No comma: the parser reads the second type as the value, so do we.
    let forms = edges(
        "module m\nconst fn f(x: dict<str i64>) -> i64 => 0\n",
        |kind| kind == TypeConstructor::Dict,
    );
    assert_eq!(forms.len(), 2);
    assert!(forms.iter().all(|form| *form != WrittenForm::Missing));
    // A second operand where no slot is left fills none.
    let forms = edges(
        "module m\nconst fn f(x: set<i64 f64>) -> i64 => 0\n",
        |kind| kind == TypeConstructor::Set,
    );
    assert_eq!(forms.len(), 1);
    // A missing first comma keeps the minimum in its own slot.
    let forms = edges(
        "module m\nconst fn f(x: rolling_window<f64 5s, 0s>) -> i64 => 0\n",
        |kind| kind == TypeConstructor::RollingWindow,
    );
    assert_eq!(forms.len(), 3);
    assert!(forms.iter().all(|form| *form != WrittenForm::Missing));
    // The stray `42` fills no slot: the type slot is missing.
    let forms = edges(
        "module m\nconst fn f(x: strip_null(42)) -> i64 => 0\n",
        |kind| kind == TypeConstructor::StripNull,
    );
    assert_eq!(forms, [WrittenForm::Missing]);
    // A missing maximum keeps the minimum in the third slot.
    let forms = edges(
        "module m\nconst fn f(x: rolling_window<f64, , 0s>) -> i64 => 0\n",
        |kind| kind == TypeConstructor::RollingWindow,
    );
    assert_eq!(forms.len(), 3);
    assert_eq!(forms[1], WrittenForm::Missing);
    assert_ne!(forms[2], WrittenForm::Missing);
}

/// TYPE-11, ERR-9: each slot of a window opens where it is written: after
/// the bracket, after its comma, or after the operand before it where that
/// comma is missing. A missing operand's gap is pinned there, and an
/// expression where the type is due leaves the type's slot empty (#1490).
#[test]
fn a_windows_missing_operands_are_pinned_at_their_own_sites() {
    // Each case: the arguments, then each slot's text, or `None` with the
    // text the slot's empty gap follows.
    let cases: [(&str, [Result<&str, &str>; 3]); 3] = [
        ("5s, 0s", [Err("<"), Ok("5s"), Ok("0s")]),
        ("f64 5s, ", [Ok("f64"), Ok("5s"), Err("5s,")]),
        ("f64 1 ..< 2, 0s", [Ok("f64"), Err("f64"), Ok("0s")]),
    ];
    for (arguments, slots) in cases {
        let text = format!("module m\nconst fn f(x: rolling_window<{arguments}>) -> i64 => 0\n");
        let (_, built) = built(&text);
        let body = &built.owners[0];
        let inputs = constructed_inputs(body, |kind| kind == TypeConstructor::RollingWindow);
        assert_eq!(inputs.len(), 3, "{text}");
        let opened = text.find("rolling_window<").expect("the window") as u32;
        for (input, slot) in inputs.iter().zip(slots) {
            let origin = body.origin(input.value.at);
            let found = |written: &str| {
                text[opened as usize..].find(written).expect("the text") as u32 + opened
            };
            match slot {
                Ok(written) => {
                    let start = found(written);
                    assert_ne!(origin.form, WrittenForm::Missing, "{arguments}");
                    assert_eq!(
                        origin.span,
                        Span::new(start, start + written.len() as u32),
                        "{arguments}"
                    );
                }
                Err(after) => {
                    let end = found(after) + after.len() as u32;
                    assert_eq!(origin.form, WrittenForm::Missing, "{arguments}");
                    assert_eq!(origin.span, Span::empty(end), "{arguments}");
                }
            }
        }
        // The type slot is read as a type and the extents as values.
        let modes: Vec<ReadMode> = inputs.iter().map(|input| input.mode).collect();
        assert_eq!(
            modes,
            [ReadMode::Type, ReadMode::Value, ReadMode::Value],
            "{arguments}"
        );
    }
}

/// TYPE-10: a list's extent is a value in its slot, whether it is a
/// number or `unbounded`; an omitted extent has no edge (#1491).
#[test]
fn a_list_extent_is_a_value_operand_in_its_slot() {
    let modes = |text: &str| {
        let (_, built) = built(text);
        let body = &built.owners[0];
        constructed_inputs(body, |kind| kind == TypeConstructor::List)
            .iter()
            .map(|input| input.mode)
            .collect::<Vec<_>>()
    };
    for (extent, expected) in [
        ("", vec![ReadMode::Type]),
        (", 3", vec![ReadMode::Type, ReadMode::Value]),
        (", unbounded", vec![ReadMode::Type, ReadMode::Value]),
    ] {
        let text = format!("module m\nconst fn f(x: list<f64{extent}>) -> i64 => 0\n");
        assert_eq!(modes(&text), expected, "{text}");
    }
}

#[test]
fn core_builds_and_verifies() {
    let mut sources = SourceMap::new();
    let files: Vec<ParsedFile> = crate::CORE_FILES
        .iter()
        .map(|(name, text)| parsed(&mut sources, name, text))
        .collect();
    let built = build(&files);
    let stats = verify(&built, &files);
    assert!(stats.owners > 300 && stats.nodes > 10_000, "{stats:?}");
    assert!(stats.equal_spans > 0, "core has equal-span wrappers");
}

#[test]
fn deep_nesting_builds_on_a_small_stack() {
    // The builder asks for more stack as it nests (`stacker`), as deep as
    // the parser's default limits let source nest.
    let operand = "(".repeat(90) + "1" + &")".repeat(90);
    let chain = vec!["x"; 300].join(" + ");
    let text = format!("module m\nconst fn f(x: i64) -> i64 => {operand} + {chain}\n");
    let thread = std::thread::Builder::new()
        .stack_size(512 * 1024)
        .spawn(move || {
            let (_, built) = built(&text);
            built.owners[0].terms.len()
        })
        .expect("a thread");
    assert!(thread.join().expect("no overflow") > 300);
}

/// The clean-parse check (#1468) finds each fault the recovery fixture
/// lowers to, and none in a fixture that parses cleanly.
#[test]
fn the_clean_parse_check_finds_recovery_and_nothing_else() {
    use super::clean::{FaultKind, counts, faults};
    let (files, recovered) = built(GOLDENS[6].1);
    let found = faults(&recovered);
    let kinds: Vec<&FaultKind> = found.iter().map(|fault| &fault.kind).collect();
    assert!(kinds.contains(&&FaultKind::Recovered), "{found:?}");
    assert!(kinds.contains(&&FaultKind::Missing), "{found:?}");
    assert!(kinds.contains(&&FaultKind::Gap), "{found:?}");
    let total = counts(&recovered);
    let count = |kind: &FaultKind| kinds.iter().filter(|each| **each == kind).count();
    assert_eq!(total.recovered, count(&FaultKind::Recovered));
    assert_eq!(total.missing, count(&FaultKind::Missing));
    assert_eq!(total.gaps, count(&FaultKind::Gap));
    let stats = verify(&recovered, &files);
    assert_eq!(
        (stats.recovered, stats.missing, stats.gaps),
        (total.recovered, total.missing, total.gaps)
    );

    for (name, text) in GOLDENS {
        if name == "recovery" {
            continue;
        }
        let (_, built) = built(text);
        assert_eq!(faults(&built), Vec::new(), "{name}");
    }
}

/// The first origin of a form in the fixture's owner.
fn first_form(body: &super::OwnerBody, form: WrittenForm) -> super::OriginId {
    body.written_subtree(body.at)
        .find(|(_, origin)| origin.form == form)
        .unwrap_or_else(|| panic!("missing {form:?}"))
        .0
}

/// A group shares its operand's term. An assignment records the store
/// and a list has no use (#1437).
#[test]
fn written_origins_record_their_uses() {
    let text =
        "module m\nconst fn f(x: i64) -> i64 {\n    var y = (x)\n    y += 1\n    return g(y)\n}\n";
    let (_, built) = built(text);
    let body = &built.owners[0];
    let used = |form| body.use_at(first_form(body, form));
    let group = used(WrittenForm::Paren).expect("a group's use");
    let operand = body.use_at(body.origin(group.at).wrapped.unwrap()).unwrap();
    assert_eq!(group.term, operand.term);
    assert_ne!(group.at, operand.at);

    let store = used(WrittenForm::Assign).expect("an assignment's use");
    assert!(matches!(
        body.term(store.term),
        Term::Apply {
            head: Head::Primitive(Primitive::Store),
            ..
        }
    ));
    // The result type's use is its type's, at the type: `-> T` stands
    // around it.
    let result = used(WrittenForm::ReturnType).expect("a result's use");
    assert_eq!(body.origin(result.at).form, WrittenForm::ScalarType);
    assert_eq!(used(WrittenForm::ArgList), None);
    assert_eq!(body.use_at(body.at), None);
}

/// Two members of one declaration, each with a first example, are two
/// owners with two keys (designer finding 5 on #1437).
#[test]
fn each_example_has_a_key_of_its_own() {
    let (_, built) = built(GOLDENS[7].1);
    let store = &built;
    let examples: Vec<&super::OwnerBody> = store.files[0]
        .example_targets
        .iter()
        .map(|(owner, _)| store.owner(*owner))
        .collect();
    let positions: Vec<u32> = store.files[0]
        .example_targets
        .iter()
        .map(|(_, target)| target.position)
        .collect();
    assert_eq!(positions, [1, 1, 1]);
    assert_eq!(examples[1].key.parent, examples[2].key.parent);
    assert_ne!(examples[1].key, examples[2].key);
    let mut keys: Vec<_> = store.owners.iter().map(|owner| owner.key).collect();
    let count = keys.len();
    keys.sort_by_key(|key| (key.file, key.parent, key.ordinal, key.example));
    keys.dedup();
    assert_eq!(keys.len(), count, "every owner has a key of its own");
}

/// A qualified callee is a reference at its `QualifiedName`, and that
/// origin records the callee edge's use: a construction's and a
/// constraint call's (designer finding 3 on #1437).
#[test]
fn a_qualified_callee_is_the_use_of_its_name() {
    let text = concat!(
        "module m\n",
        "const fn f() -> i64 => pc::Box<i64>(value: 1).value\n",
        "const fn g<T>(x: T) -> T requires pc::comparable(T) => x\n",
    );
    let (_, built) = built(text);
    for (index, kind) in [
        (0, WrittenForm::TypedConstructor),
        (1, WrittenForm::ConstraintCall),
    ] {
        let body = &built.owners[index];
        let call = first_form(body, kind);
        let (name, _) = body
            .written_subtree(call)
            .find(|(_, origin)| origin.form == WrittenForm::QualifiedName)
            .expect("a qualified name");
        let named = body.use_at(name).expect("the name's use");
        let applied = body.use_at(call).expect("the call's use");
        let callee = match body.term(applied.term) {
            Term::Apply {
                head: Head::Callable(callee),
                ..
            } => *callee,
            Term::Apply { inputs, .. } => {
                inputs
                    .iter()
                    .find(|input| input.role == Role::Operand(Operand::Callee))
                    .expect("a callee input")
                    .value
            }
            other => panic!("{other:?}"),
        };
        assert_eq!(named, callee, "{kind:?}");
    }
}

/// The operands of a function type's result and of a logical predicate
/// keep their own edges: a `ref` stays at the result's edge (FN-16), and
/// a missing operand leaves the other in its place and mode (GEN-15).
#[test]
fn edges_keep_their_sites_places_and_modes() {
    let (_, built_types) =
        built("module m\nconst fn apply(f: const fn() -> ref i64) -> i64 => 1\n");
    let body = &built_types.owners[0];
    let result = body
        .terms
        .iter()
        .find_map(|term| match term {
            Term::Apply {
                head: Head::Primitive(Primitive::Type(super::terms::TypeConstructor::Function(_))),
                inputs,
            } => inputs
                .iter()
                .find(|input| input.role == Role::Operand(Operand::Result)),
            _ => None,
        })
        .expect("the result edge");
    let edge = body.origin(result.at);
    assert_eq!(edge.form, WrittenForm::ReturnType);
    assert!(edge.tokens.iter().any(|(_, site)| &*site.text == "ref"));
    assert_eq!(body.origin(result.value.at).form, WrittenForm::ScalarType);

    // Each requirement, with which of its operands is missing.
    let cases = [
        ("Flag &&", [false, true]),
        ("Flag ||", [false, true]),
        ("&& Flag", [true, false]),
    ];
    for (requirement, missing) in cases {
        let (_, built) = built(&format!(
            "module m\nconst fn f<const Flag: bool>() -> i64 requires {requirement} => 1\n"
        ));
        let body = &built.owners[0];
        let inputs = body
            .terms
            .iter()
            .find_map(|term| match term {
                Term::Apply {
                    head:
                        Head::Primitive(Primitive::Predicate(
                            super::terms::Predicate::And | super::terms::Predicate::Or,
                        )),
                    inputs,
                } => Some(inputs),
                _ => None,
            })
            .expect("a logical predicate");
        let places: Vec<(Role, ReadMode, bool)> = inputs
            .iter()
            .map(|input| {
                let absent = body.origin(input.value.at).form == WrittenForm::Missing;
                (input.role.clone(), input.mode, absent)
            })
            .collect();
        assert_eq!(
            places,
            [
                (Role::Operand(Operand::Left), ReadMode::Value, missing[0]),
                (
                    Role::Operand(Operand::Right),
                    ReadMode::Conditional,
                    missing[1]
                ),
            ],
            "{requirement}"
        );
    }
}

/// Whether the verifier rejects `built` once `change` has changed its first
/// owner.
fn rejects(
    files: &[ParsedFile],
    built: &super::BodyStore,
    change: impl FnOnce(&mut OwnerBody),
) -> bool {
    let mut store = built.clone();
    change(Arc::make_mut(&mut store.owners[0]));
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| verify(&store, files))).is_err()
}

/// A site of another file is none of this one, even at the same preorder
/// position and span.
#[test]
fn the_verifier_rejects_a_site_of_another_file() {
    use super::owner::OwnerId;
    use super::sites::{Site, SiteIndex};

    let text = "module m\ntest t {\n    fn h() -> i64 => 1\n    assert h() == 1\n}\n";
    let mut sources = SourceMap::new();
    let files = vec![
        parsed(&mut sources, "first.hgl", text),
        parsed(&mut sources, "second.hgl", text),
    ];
    let built = build(&files);
    assert_eq!(built.owners.len(), 4);
    assert!(!rejects(&files, &built, |_| {}));
    assert!(rejects(&files, &built, |body| {
        let mut entries: Vec<_> = body.sites.entries().collect();
        let (_, _, site) = entries
            .iter_mut()
            .find(|(_, _, site)| site.owner == OwnerId(1))
            .expect("a site of the helper");
        *site = Site {
            owner: OwnerId(3),
            ..*site
        };
        body.sites = SiteIndex::new(files[0].file, entries);
    }));
}

/// A written name uses the term made at it, and no other of its owner. A
/// group shares the term of what it holds.
#[test]
fn the_verifier_rejects_a_use_of_another_term() {
    let text = "module m\nconst fn f(x: i64, y: i64) -> i64 => (x) - y\n";
    let (files, built) = built(text);
    let start = text.find("(x) - y").expect("the operands") as u32;
    assert!(rejects(&files, &built, |body| {
        let at = |start| {
            let span = Span::new(start, start + 1);
            body.origins
                .iter()
                .position(|origin| origin.written && origin.span == span)
                .expect("a written name")
        };
        let (x, y) = (at(start + 1), at(start + 6));
        let (left, right) = (body.uses[x].unwrap(), body.uses[y].unwrap());
        assert_ne!(left.term, right.term);
        body.uses[x].as_mut().unwrap().term = right.term;
        body.uses[y].as_mut().unwrap().term = left.term;
    }));
}

/// FN-17: a function type that writes `-> T` has it as its result, and one
/// that does not has none.
#[test]
fn the_verifier_rejects_a_result_in_another_role() {
    built("module m\nconst fn apply(f: const fn(i64)) -> i64 => 1\n");
    let (files, built) = built("module m\nconst fn apply(f: const fn() -> ref i64) -> i64 => 1\n");
    assert!(rejects(&files, &built, |body| {
        let result = body
            .terms
            .iter_mut()
            .find_map(|term| match term {
                Term::Apply { inputs, .. } => inputs
                    .iter_mut()
                    .find(|input| input.role == Role::Operand(Operand::Result)),
                _ => None,
            })
            .expect("the result edge");
        result.role = Role::Positional;
    }));
}

/// GEN-15: the left operand of a predicate is a value or a type that is
/// read, and only the right one of `&&` is conditional.
#[test]
fn the_verifier_rejects_another_read_mode_of_a_predicate() {
    let (files, built) =
        built("module m\nconst fn f<const Flag: bool>() -> i64 requires Flag && => 1\n");
    for (mode, rejected) in [
        (ReadMode::Value, false),
        (ReadMode::Cold, true),
        (ReadMode::Place, true),
        (ReadMode::Conditional, true),
    ] {
        let found = rejects(&files, &built, |body| {
            let left = body
                .terms
                .iter_mut()
                .find_map(|term| match term {
                    Term::Apply {
                        head: Head::Primitive(Primitive::Predicate(_)),
                        inputs,
                    } => inputs
                        .iter_mut()
                        .find(|input| input.role == Role::Operand(Operand::Left)),
                    _ => None,
                })
                .expect("the left operand");
            left.mode = mode;
        });
        assert_eq!(found, rejected, "{mode:?}");
    }
}

/// Two files can hold clones of one syntax tree, whose nodes compare
/// equal: each file's nodes are checked for themselves.
#[test]
fn files_that_share_a_syntax_tree_verify() {
    let mut sources = SourceMap::new();
    // The documentation fixture: a declaration with a runnable example.
    let text = GOLDENS[7].1;
    let first = parsed(&mut sources, "first.hgl", text);
    let second = ParsedFile {
        file: sources.add("second.hgl", text).expect("a source file"),
        ..first.clone()
    };
    assert!(!first.examples.is_empty());
    let files = vec![first, second];
    let built = build(&files);
    let stats = verify(&built, &files);
    assert_eq!(stats.files, 2);
    // TYPE-18: identical input trees still have separate owners.
    for (header, file) in files.iter().enumerate() {
        let owner = built.files[header].items[0];
        let body = built.owner(owner);
        assert_eq!(body.key.file as usize, header);
        let other = files[1 - header].file;
        assert!(
            body.sites
                .at(Location::new(file.file, body.span()))
                .is_some()
        );
        assert!(body.sites.at(Location::new(other, body.span())).is_none());
    }
}

/// The walk the phase passes read a body by (#1439): each term once,
/// a compound assignment's shared place included; what a lambda holds
/// marked so; written nodes in source order.
#[test]
fn the_walk_reaches_each_term_once_in_written_order() {
    let text = concat!(
        "module m\n",
        "fn node(x: i64) -> i64 {\n",
        "    state total: i64 = 0\n",
        "    when x {\n",
        "        total += 1\n",
        "        let f = fn(v: i64) => { state inner: i64 = 0\n v }\n",
        "    }\n",
        "}\n",
    );
    let (_, built) = built(text);
    let body = &built.owners[0];
    let roots: Vec<_> = super::walk::roots(body).collect();
    let reached = super::walk::reached(body, roots.iter().copied());
    let mut terms: Vec<_> = reached.iter().map(|reached| reached.term).collect();
    terms.sort();
    terms.dedup();
    assert_eq!(terms.len(), reached.len(), "each term once");
    assert_eq!(reached.len(), body.terms.len(), "every term is reached");

    let written = super::walk::written(body, roots);
    let orders: Vec<u32> = written
        .iter()
        .map(|node| body.origin(node.site).source_order)
        .collect();
    assert!(
        orders.windows(2).all(|pair| pair[0] < pair[1]),
        "{orders:?}"
    );
    let states: Vec<bool> = written
        .iter()
        .filter(|node| body.origin(node.site).form == WrittenForm::StateDecl)
        .map(|node| node.in_lambda)
        .collect();
    assert_eq!(states, [false, true]);
    // The `+=` is one written node, however many terms it lowered to.
    let assignments = written
        .iter()
        .filter(|node| body.origin(node.site).form == WrittenForm::Assign)
        .count();
    assert_eq!(assignments, 1);
}

/// A recovered use retains the span of the written origin it wraps (#1439).
#[test]
fn recovery_keeps_the_written_span() {
    let (_, recovered) = super::tests::built(GOLDENS[6].1);
    let mut gaps = 0;
    for body in &recovered.owners {
        for &site in &body.term_sites {
            let origin = body.origin(site);
            if origin.form == WrittenForm::Recovered
                && let Some(written) = origin.wrapped
            {
                gaps += 1;
                assert_eq!(body.origin(written).span, origin.span);
            }
        }
    }
    assert!(gaps > 0, "the recovery golden has a recovered node");
}

/// What the type and constant readers ask of a use (#1440): what holds
/// it, by slot or by parent edge; the name it writes, a wrapper writing
/// none; its text, a space where trivia stood; and a node with no term
/// of its own, found among its operation's descendants.
#[test]
fn a_use_answers_what_holds_it_and_how_it_is_written() {
    use super::owner::Slot;
    use super::walk::{Edge, Holder};
    let text = concat!(
        "module m\n",
        "struct Box<T> { value: T }\n",
        "const fn f(a: list<i64,  2 /* two */ + 1>, b: Box<pc::Curve>) -> i64 => (a)[0]\n",
    );
    let (_, built) = built(text);
    let body = built
        .owners
        .iter()
        .find(|owner| owner.declaration.role == OwnerRole::Function)
        .expect("the function");
    let parents = &body.parents;
    let list = body.root(Slot::ParamType(0)).expect("a's type");
    assert_eq!(
        parents.holder(list.term),
        Some((Holder::Root(Slot::ParamType(0)), list.at))
    );
    assert_eq!(super::walk::text(body, list), "list<i64, 2 + 1>");
    // The size, the list's second input, held by it.
    let Term::Apply { inputs, .. } = body.term(list.term) else {
        panic!("a list type is an application");
    };
    let size = inputs[1].value;
    assert_eq!(
        parents.holder(size.term),
        Some((
            Holder::Term {
                parent: list,
                edge: Edge::Input(1)
            },
            size.at
        ))
    );
    assert_eq!(parents.root(size.term), Some(Slot::ParamType(0)));
    assert_eq!(super::walk::text(body, size), "2 + 1");
    // `Box<pc::Curve>`: the name the specialization writes, and its
    // argument's qualified name.
    let boxed = body.root(Slot::ParamType(1)).expect("b's type");
    assert_eq!(
        super::walk::name(body, boxed).map(|name| &*name.text),
        Some("Box")
    );
    let Term::Apply { inputs, .. } = body.term(boxed.term) else {
        panic!("a generic named type is a specialization");
    };
    let curve = inputs.last().expect("the argument").value;
    assert_eq!(
        super::walk::name(body, curve).map(|name| &*name.text),
        Some("Curve")
    );
    assert_eq!(
        parents.ancestors(curve.term).collect::<Vec<_>>(),
        [boxed],
        "the specialization holds its argument"
    );
    // `(a)[0]`: the group writes no name of its own; its operand does.
    let reached = super::walk::written(body, super::walk::roots(body));
    let index = reached
        .iter()
        .find(|node| body.origin(node.site).form == WrittenForm::Index)
        .expect("the index");
    let Term::Apply { inputs, .. } = body.term(index.term) else {
        panic!("an index is an application");
    };
    // The index's base is the group's use of `a`'s term.
    let group = inputs[0].value;
    assert_eq!(body.origin(group.at).form, WrittenForm::Paren);
    assert_eq!(super::walk::name(body, group), None);
    let operand = super::walk::ungrouped(body, group);
    assert_ne!(operand.at, group.at);
    assert_eq!(parents.holder(operand.term).unwrap().1, group.at);
    assert_eq!(
        super::walk::name(body, operand).map(|name| &*name.text),
        Some("a")
    );
}

/// An empty `{}` of configuration has no term: the operation keeps it
/// as a written node among its descendants, before its operand
/// (#1440).
#[test]
fn an_empty_configuration_stays_among_its_operations_nodes() {
    use super::owner::Slot;
    let (_, built) = built("module m\nconst A: i64 = -{} 1\nconst B: i64 = -(1 +{x: 1} 2)\n");
    let configured = |name: &str| {
        let body = built
            .owners
            .iter()
            .find(|owner| owner.declaration.name.as_ref().map(|name| &*name.text) == Some(name))
            .expect("the constant");
        let value = body.root(Slot::Value).expect("its value");
        let operator = body
            .origin(value.at)
            .tokens
            .first()
            .expect("the minus")
            .1
            .span;
        let Term::Apply { inputs, .. } = body.term(value.term) else {
            panic!("a negation is an application");
        };
        let before = body
            .origin(inputs.last().expect("the operand").at)
            .span
            .start;
        super::walk::written_within(body, value, operator.end, before)
            .any(|origin| origin.form == WrittenForm::OperatorConfig)
    };
    assert!(configured("A"));
    // The configuration inside the operand is the operand's own.
    assert!(!configured("B"));
}

#[test]
fn unfinished_group_keeps_the_last_written_parenthesis() {
    // EXPR-1, ERR-9: only a written operand can replace its group.
    let source = "module m\nconst fn incomplete() -> i64 => ((\n";
    let (_, built) = built(source);
    let body = &built.owners[0];
    let Term::Region {
        tail: Some(tail), ..
    } = body.term(body.root(super::Slot::Body).unwrap().term)
    else {
        panic!("an arrow region");
    };
    let operand = super::walk::ungrouped(body, *tail);
    let start = source.rfind('(').unwrap() as u32;
    assert_eq!(body.origin(operand.at).span, Span::new(start, start + 1));
}

/// LEX-17, UNIT-6: a local binding whose type closes with a glued `>=`
/// recovers its initializer boundary on `Term::Bind` instead of placing the
/// RHS in a `Recovered` gap after the binding (#1481).
#[test]
fn a_local_with_glued_type_close_keeps_its_initializer_on_the_binder() {
    let body = store(concat!(
        "module m\n",
        "const fn f() {\n",
        "    let xs: list<i64>=xs\n",
        "    var ys: Box<i64>=ys\n",
        "    let unclosed: list<list<i64>=unclosed\n",
        "    let missing: list<i64>=\n",
        "    var plain: list<i64>\n",
        "    let broken: rolling_window<i64, a >=\n",
        "}\n",
    ));
    let owner = &body.owners[0];
    let root = owner.root(super::Slot::Body).expect("body root");
    let Term::Region { steps, tail: None } = owner.term(root.term) else {
        panic!("expected a block region without a tail");
    };
    assert_eq!(steps.len(), 6);

    // The first three bindings each lower directly to `Term::Bind` (no
    // `Recovered` wrapper) with both annotation and lexical RHS default.
    for (index, expected) in [(0, "xs"), (1, "ys"), (2, "unclosed")] {
        let step = steps[index];
        assert_ne!(owner.origin(step.at).form, WrittenForm::Recovered);
        let Term::Bind { binder } = owner.term(step.term) else {
            panic!("step {index} should lower directly to Term::Bind");
        };
        assert!(binder.annotation.is_some());
        let init = binder.default.expect("glued initializer recovered");
        let Term::Ref(super::terms::NameKey::Lexical(path)) = owner.term(init.term) else {
            panic!("step {index} initializer should be a lexical ref");
        };
        assert_eq!(path.len(), 1);
        assert_eq!(&*path[0].text, expected);
    }

    // `let missing: list<i64>=` recovers a `Missing` initializer gap, matching
    // `let missing: list<i64> =`.
    let Term::Bind { binder } = owner.term(steps[3].term) else {
        panic!("step 3 should lower directly to Term::Bind");
    };
    let missing_init = binder.default.expect("missing initializer after `>=`");
    assert_eq!(owner.origin(missing_init.at).form, WrittenForm::Missing);
    assert!(matches!(
        owner.term(missing_init.term),
        Term::Gap { surviving } if surviving.is_empty()
    ));

    // `var plain: list<i64>` has no `=` and no glued `>=`, so no initializer.
    let Term::Bind { binder } = owner.term(steps[4].term) else {
        panic!("step 4 should lower directly to Term::Bind");
    };
    assert!(binder.annotation.is_some());
    assert!(binder.default.is_none());

    // `let broken: rolling_window<i64, a >=` ends with a `BinaryExpr`'s `>=`,
    // not a closing angle token, so it does not fabricate an initializer.
    let Term::Bind { binder } = owner.term(steps[5].term) else {
        panic!("step 5 should lower directly to Term::Bind");
    };
    assert!(binder.annotation.is_some());
    assert!(binder.default.is_none());
}

/// LEX-17, UNIT-8: a glued `>=` closes the type of a `var` or a
/// function-typed parameter and no more, since the parser reads no default
/// there; a field named `var` (LEX-9) still keeps its default (#1655).
#[test]
fn a_glued_close_makes_a_default_only_where_one_is_read() {
    let parameter = |text: &str| {
        let tree = store(&format!("module m\nconst fn f({text}) {{}}\n"));
        let parameters = tree.owners[0].declaration.parameters.clone();
        let first = parameters.first().expect("a parameter").clone();
        (first.default.is_some(), first.assign.is_some())
    };
    assert_eq!(parameter("var v: list<i64>=v"), (false, false));
    assert_eq!(parameter("cb: fn(i64) -> list<i64>=cb"), (false, false));
    assert_eq!(parameter("p: list<i64>=p"), (true, true));
    let tree = store("module m\nstruct S {\n    xs: list<i64>\n    var: list<i64>=xs\n}\n");
    let members = &tree.owners[0].declaration.members;
    assert_eq!(members.len(), 2);
    assert!(members[1].default.is_some() && members[1].assign.is_some());
    // NATIVE-6: a native property stops after its type; the glued `>=`
    // creates neither a default nor an assignment (#1736).
    let tree = store("module m\nnative type Handle {\n    xs: list<i64>=\n}\n");
    let members = &tree.owners[0].declaration.members;
    assert_eq!(members.len(), 1);
    assert!(members[0].default.is_none() && members[0].assign.is_none());
}

#[test]
fn binder_passing_distinguishes_const_as_a_name() {
    // FN-5, FN-15, FN-16: only a modifier before the name sets the mode.
    use super::terms::Passing;
    let tree = store("module m\nfn f(const: i64, const n: i64, var v: i64, ref r: i64) {}\n");
    let params = &tree.owners[0].declaration.parameters;
    let modes: Vec<_> = params
        .iter()
        .map(|parameter| {
            (
                &*parameter.parameter_name().unwrap().text,
                parameter.passing,
            )
        })
        .collect();
    assert_eq!(
        modes,
        [
            ("const", Passing::Ordinary),
            ("n", Passing::Const),
            ("v", Passing::Var),
            ("r", Passing::Ref)
        ]
    );
}

/// GEN-14: one more independent entry adds the same number of terms
/// and origins even beside overlapping runs (#2198).
#[test]
fn independent_angle_runs_cost_their_sum() {
    let size = |count: usize, rest: &str| {
        let runs = "a<b,c>(d),".repeat(count);
        let text = format!("module m\nconst fn read() -> bool => f([{runs}{rest}])\n");
        let store = store(&text);
        let body = &store.owners[0];
        assert!(body.limited_choices.is_empty(), "{text}");
        (body.origins.len() - body.primary, body.terms.len())
    };
    for rest in ["1", "a<b,c>(d) + a<b,c>(d)"] {
        let sizes = [10, 11, 200, 201].map(|count| size(count, rest));
        assert_eq!(sizes[1].0 - sizes[0].0, sizes[3].0 - sizes[2].0, "{rest}");
        assert_eq!(sizes[1].1 - sizes[0].1, sizes[3].1 - sizes[2].1, "{rest}");
    }
}

/// GEN-14: a 24-way overlap must not allocate all 2^24 subtrees.
/// Count actual retained nodes rather than measuring elapsed time.
#[test]
fn angle_expansion_stays_within_the_expression_allowance() {
    let list = ["a<b,c>(d)"; 24].join(" + ");
    for expr in [
        format!("f({list})"),
        format!("[{list}]"),
        ["a<b>(c)"; 24].join(" + "),
    ] {
        let text = format!("module m\nconst fn f() -> bool => {expr}\n");
        let store = store(&text);
        let body = &store.owners[0];
        let [choice] = body.limited_choices.as_slice() else {
            panic!("{expr}")
        };
        let written = body.origin(body.term_site(*choice)).written_node_count as usize;
        let covered: usize = body
            .comparisons
            .iter()
            .map(|(_, order)| order.ranges.len())
            .sum();
        let allowance = 10_000 + 16 * written;
        assert!(covered <= allowance);
        assert!(body.origins.len() <= body.primary + allowance);
        assert!(body.terms.len() <= 2 * (body.primary + allowance));
    }
}

/// GEN-14, FN-10: an arrow exposed in a default opens the first scope.
/// The second argument belongs to the enclosing call.
#[test]
fn angle_split_opens_the_alternate_arrow_scope() {
    let text = "module m\nfn f(v:bool = g(fn(x) => x<b,c>(d))) {}\n";
    let store = store(text);
    let body = &store.owners[0];
    let [(_, order)] = body.comparisons.as_slice() else {
        panic!("one choice")
    };
    let site = |slice: &str| {
        order
            .ids()
            .find(|&id| {
                let span = body.origin(id).span;
                &text[span.start as usize..span.end as usize] == slice
            })
            .unwrap()
    };
    let arrow = site("=> x<b");
    assert_eq!(body.origin(arrow).enclosing_scope, Some(arrow));
    assert_eq!(body.origin(site("x<b")).enclosing_scope, Some(arrow));
    assert_eq!(body.origin(site("c>(d)")).enclosing_scope, Some(body.at));
}

/// GEN-14: nested calls share the entire inner expression. Both the
/// number of selections and the space for their preorders stay linear.
#[test]
fn angle_reading_nested_calls_share_the_inner_preorder() {
    for (depth, leaf) in [
        (80, "1".to_owned()),
        (20, format!("[{}]", ["1"; 3500].join(","))),
    ] {
        let text = format!(
            "module m\nconst fn read() -> i64 => {}{leaf}{}\n",
            "id<1>(".repeat(depth),
            ")".repeat(depth)
        );
        let store = store(&text);
        let body = &store.owners[0];
        assert!(body.limited_choices.is_empty());
        assert_eq!(body.comparisons.len(), depth);
        for (_, order) in &body.comparisons {
            assert!(order.ranges.len() < 16);
        }
    }
}

/// GEN-14: shared storage does not make traversal free. Bound the
/// actual sizes of the preorders visited across all overlapping arms.
#[test]
fn angle_overlap_charges_visits_to_a_wide_shared_argument() {
    let big = ["1"; 1_000].join(",");
    let runs = ["a<b,c>(d)"; 20].join(" + ");
    let text = format!("module m\nconst fn read() -> bool => f([{big}],{runs})\n");
    let store = store(&text);
    let body = &store.owners[0];
    let [outer] = body.limited_choices.as_slice() else {
        panic!("the overlapping arguments exceed the allowance")
    };
    let written = |term| body.origin(body.term_site(term)).written_node_count as usize;
    let visits: usize = body
        .comparisons
        .iter()
        .map(|(term, order)| written(*term).max(order.ids().count()))
        .sum();
    assert!(visits <= 10_000 + hgl_parser::Limits::DEFAULT.nesting * written(*outer));
}

fn silent_parse(sources: &SourceMap, file: hgl_source::FileId) -> hgl_parser::Parse {
    let mut diagnostics = Diagnostics::new();
    let tokens = lex(sources, file, &mut diagnostics);
    let tree = parse(
        sources,
        file,
        &tokens,
        Entry::SourceFile,
        Limits::DEFAULT,
        &mut diagnostics,
    );
    assert!(diagnostics.is_empty());
    tree
}

/// UNIT-11, GEN-6h: a matching source alone cannot certify another
/// parse or an attachment created with missing declarations.
#[test]
fn pinned_core_requires_the_whole_parsed_text() {
    let mut sources = SourceMap::new();
    let (name, text) = crate::CORE_FILES[0];
    let other = sources.add("other.hgl", "module core\n").unwrap();
    let file = sources.add_supplied(name, text).unwrap();
    let attach = |tree, omit| {
        let input = crate::CoreInput::new(sources.file(file).clone(), tree, omit);
        Arc::new(input).attach(file)
    };
    let tree = silent_parse(&sources, file);
    assert!(attach(tree.clone(), vec![]).shares_core_at(0));
    assert!(!attach(tree, vec![Span::empty(0)]).shares_core_at(0));
    let different = silent_parse(&sources, other);
    assert!(!attach(different, vec![]).shares_core_at(0));
}

/// UNIT-11, GEN-14, TST-13: only an explicit, identical attachment
/// qualifies. The owner and file offsets are allowed to change.
#[test]
fn bundled_verification_follows_the_input() {
    let mut sources = SourceMap::new();
    let text = "module core\nfn f(v:bool = g(fn(x) => x<b,c>(d))) {}\n";
    let file = sources.add("core.hgl", text).unwrap();
    let tree = silent_parse(&sources, file);
    assert_ne!(tree.comparisons, Default::default());
    let source = sources.file(file).clone();
    let base = Arc::new(crate::CoreInput::new(source.clone(), tree.clone(), vec![]));
    let input = base.attach(file);
    let slot = input.verification().unwrap();
    assert!(slot.get().is_none());
    let first = std::slice::from_ref(&input);
    let cold = verify(&build(first), first);
    assert!(slot.get().is_some());
    assert_eq!(cold, verify(&build(first), first));

    let mut sources = SourceMap::new();
    let user = parsed(&mut sources, "a.hgl", "module aaa\nstruct A {}\n");
    let file = sources.add("core.hgl", text).unwrap();
    let mut fresh = ParsedFile::new(file, &tree).with_source(source);
    fresh.compiler_supplied = true;
    assert!(!fresh.shares_core());
    let uncached = [user.clone(), fresh];
    let warm = [user, base.attach(file)];
    assert_eq!(
        verify(&build(&warm), &warm),
        verify(&build(&uncached), &uncached)
    );

    let mut changed = input.clone();
    changed.comparisons = Default::default();
    assert!(!changed.shares_core());
    let mut changed = input.clone();
    changed.omit.push(Span::empty(0));
    assert!(!changed.shares_core());
    let mut changed = input.clone();
    changed.root = warm[0].root.clone();
    assert!(!changed.shares_core());
    let mut changed = input.clone();
    changed.source = None;
    assert!(!changed.shares_core());
    let mut changed = input.clone();
    changed.compiler_supplied = false;
    assert!(!changed.shares_core());
    let mut changed = input.clone();
    changed.rejection_owner = true;
    assert!(!changed.shares_core());
    let mut changed = input;
    changed.supplied_configuration = Some(0);
    assert!(!changed.shares_core());
}

fn bundled_file(
    sources: &mut SourceMap,
    text: &str,
    omit: Vec<Span>,
) -> (hgl_source::FileId, Arc<crate::CoreInput>) {
    let file = sources.add_supplied("core.hgl", text).unwrap();
    let tree = silent_parse(sources, file);
    (
        file,
        Arc::new(crate::CoreInput::new(
            sources.file(file).clone(),
            tree,
            omit,
        )),
    )
}

/// UNIT-11, TST-13: two checks can share unbound core owners. Restoring
/// an omitted declaration changes only the store for its rejection case.
#[test]
fn bundled_bodies_are_shared_across_checks_and_isolated_on_restore() {
    let mut sources = SourceMap::new();
    let text = "module core\nstruct A {}\nfn f() {}\n";
    let span = store(text).owners[1].span();
    let (file, base) = bundled_file(&mut sources, text, vec![span]);
    let check = || build(&[base.attach(file)]);
    let cold = std::thread::scope(|scope| {
        let other = scope.spawn(check);
        let first = check();
        assert!(Arc::ptr_eq(
            &first.owners[0],
            &other.join().unwrap().owners[0]
        ));
        first
    });
    let restored = cold.restored(0, span);
    assert!(Arc::ptr_eq(&cold.owners[0], &restored.owners[0]));
    assert!(!restored.owners[1].declaration.omitted);

    let user = parsed(&mut sources, "a.hgl", "module aaa\nstruct U {}\n");
    let mut files = [base.attach(file), user];
    let warm = build(&files);
    verify(&warm, &files);
    assert!(Arc::ptr_eq(&cold.owners[1], &warm.owners[1]));
    assert!(warm.owners[1].declaration.omitted);
    files[0].bundled = None;
    let fresh = build(&files);
    assert_eq!(
        dump_store(&warm, View::Full),
        dump_store(&fresh, View::Full)
    );
    assert!(!Arc::ptr_eq(&warm.owners[0], &fresh.owners[0]));
    assert!(!Arc::ptr_eq(&warm.owners[2], &fresh.owners[2]));

    let mut changed = base.attach(file);
    changed.omit.clear();
    assert!(!build(&[changed]).owners[1].declaration.omitted);
}

/// UNIT-11: matching the supplied file and header position is insufficient
/// if an earlier file adds owners and shifts every embedded OwnerId.
#[test]
fn bundled_bodies_require_the_same_owner_offset() {
    let mut sources = SourceMap::new();
    sources.add_supplied("first.hgl", "module core\n").unwrap();
    let (file, base) = bundled_file(&mut sources, "module core part more\nfn f() {}\n", vec![]);
    let empty = parsed(&mut sources, "empty.hgl", "module m\n");
    let cold = build(&[empty, base.attach(file)]);
    let prefix = parsed(&mut sources, "m.hgl", "module m\nstruct U {}\n");
    let shifted = [prefix, base.attach(file)];
    let rebuilt = build(&shifted);
    verify(&rebuilt, &shifted);
    assert!(!Arc::ptr_eq(&cold.owners[0], &rebuilt.owners[1]));
    assert_eq!(rebuilt.files[1].items[0].index(), 1);
}
