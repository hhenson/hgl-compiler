//! Goldens and checks of the body tree (#1437).
//!
//! Each fixture under `goldens/` is built alone and printed in the full
//! view; the text must equal its `.txt` golden. Set `HGL_BLESS=1` to
//! rewrite the goldens after a deliberate change, and review the diff.

use std::sync::Arc;

use hgl_diagnostics::{Code, Diagnostics, Location};
use hgl_lexer::{lex, literal};
use hgl_parser::documentation::parse_examples;
use hgl_parser::{Entry, HasSpan, Limits, SyntaxKind, parse};
use hgl_source::{SourceMap, Span};

use super::dump::{View, store as dump_store};
use super::origin::WrittenForm;
use super::owner::{OwnerBody, OwnerRole};
use super::terms::{
    CollectionMode, Head, Input, Match, Operand, Primitive, ReadMode, Role, StaticChoice, Term,
    TypeConstructor,
};
use super::{BodyStore, build, verify};
use crate::{ParsedFile, codes};

/// The fixtures, each `goldens/NAME.hgl` with its golden `goldens/NAME.txt`.
const GOLDENS: [(&str, &str); 9] = [
    ("worked_example", include_str!("goldens/worked_example.hgl")),
    ("declarations", include_str!("goldens/declarations.hgl")),
    ("expressions", include_str!("goldens/expressions.hgl")),
    ("statements", include_str!("goldens/statements.hgl")),
    ("types", include_str!("goldens/types.hgl")),
    ("application", include_str!("goldens/application.hgl")),
    ("recovery", include_str!("goldens/recovery.hgl")),
    ("documentation", include_str!("goldens/documentation.hgl")),
    ("services", include_str!("goldens/services.hgl")),
];

/// Parses `text` as one file with its runnable examples (SDOC-9), as the
/// driver does for analysis with tests.
fn parsed(sources: &mut SourceMap, name: &str, text: &str) -> ParsedFile {
    let file = sources.add(name, text).expect("a source file");
    let mut diagnostics = Diagnostics::new();
    let tokens = lex(sources, file, &mut diagnostics);
    literal::validate_literals(sources, file, &tokens, &mut diagnostics);
    let tree = parse(
        sources,
        file,
        &tokens,
        Entry::SourceFile,
        Limits::default(),
        &mut diagnostics,
    );
    let root = tree.syntax();
    let mut parsed = ParsedFile::new(file, &tree);
    // As the driver marks them: Core's own source is not warned of.
    parsed.compiler_supplied = name.starts_with("<core>/");
    parsed.examples = parse_examples(sources, file, &root, Limits::default(), &mut diagnostics);
    parsed
}

/// Build the source inputs of analyser unit tests without exposing parse handles.
pub(crate) fn analyse_files(
    sources: &SourceMap,
    files: &[hgl_source::FileId],
    diagnostics: &mut Diagnostics,
) -> Program {
    crate::analyse(&test_inputs(sources, files, diagnostics), diagnostics)
}

/// Analyse the same unit-test inputs while collecting GEN-5 decisions.
pub(crate) fn analyse_files_with_selections(
    sources: &SourceMap,
    files: &[hgl_source::FileId],
    diagnostics: &mut Diagnostics,
) -> (Program, Vec<crate::selections::Call>) {
    crate::analyse_with_selections(&test_inputs(sources, files, diagnostics), diagnostics)
}

fn test_inputs(
    sources: &SourceMap,
    files: &[hgl_source::FileId],
    diagnostics: &mut Diagnostics,
) -> Vec<ParsedFile> {
    files
        .iter()
        .map(|&file| {
            let tokens = lex(sources, file, diagnostics);
            let tree = parse(
                sources,
                file,
                &tokens,
                Entry::SourceFile,
                Limits::default(),
                diagnostics,
            );
            let mut parsed = ParsedFile::new(file, &tree);
            parsed.compiler_supplied = sources.file(file).name().starts_with("<core>/");
            parsed
        })
        .collect()
}

/// Builds the text alone, and verifies it.
fn built(text: &str) -> (Vec<ParsedFile>, Arc<BodyStore>) {
    let mut sources = SourceMap::new();
    let files = vec![parsed(&mut sources, "fixture.hgl", text)];
    let built = build(&files);
    verify(&built, &files);
    (files, built)
}

/// Unit tests of readers receive only the verified store.
pub(crate) fn store(text: &str) -> Arc<BodyStore> {
    built(text).1
}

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
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("src/body/goldens")
        .join(format!("{name}.txt"))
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
    // two arguments.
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
    let [one, two] = [0, 1].map(|index| {
        let Term::Apply {
            head: Head::Callable(_),
            inputs,
        } = body.term(select[index].body.term)
        else {
            panic!("both arms call g")
        };
        inputs
    });
    assert_eq!(one.len(), 1);
    assert_eq!(two.len(), 2);
    let Term::Apply { inputs, .. } = body.term(two[0].value.term) else {
        panic!("comparison")
    };
    assert_eq!(inputs[0].value.term, guard.term);
    let comma = body.origin(body.origin(select[1].body.at).arguments.unwrap());
    assert_eq!(
        comma
            .tokens
            .iter()
            .map(|(_, token)| token.text.as_ref())
            .collect::<Vec<_>>(),
        ["(", ",", ")"]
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
fn the_site_index_answers_as_node_at_for_equal_spans_and_misses() {
    // An expression statement and its call cover the same bytes: the
    // outermost, the statement, answers, as `node_at`'s scan finds it.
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

/// TST-13, SDOC-9: restoring one item must produce the complete diagnostics
/// of a fresh analysis, including examples attached to that declaration.
#[test]
fn rejection_checks_restore_only_the_requested_item() {
    let mut sources = SourceMap::new();
    let mut file = parsed(
        &mut sources,
        "reject.hgl",
        concat!(
            "module cases\n",
            "use missing::{thing}\n",
            "/**\nAn example.\n\nExamples:\n    ```hgl\n    assert 1\n    ```\n*/\n",
            "export const fn documented() -> bool => 1\n",
            "test {\n    const fn helper() -> i64 => true\n}\n",
            "test bad { assert true }\ntest bad { assert false }\n",
        ),
    );
    let built = build(std::slice::from_ref(&file));
    let header = &built.files[0];
    file.omit.push(header.origin(header.imports[0].at).span);
    for owner in &built.owners {
        if matches!(
            owner.declaration.role,
            OwnerRole::Function | OwnerRole::Test
        ) {
            file.omit.push(owner.span());
        }
    }
    assert_eq!(file.omit.len(), 5);
    file.omit.remove(3); // TST-1: the first test survives, the second duplicates it.
    let mut surviving = Diagnostics::new();
    let (_, checks) = crate::analyse_for_rejections(std::slice::from_ref(&file), &mut surviving);
    assert!(!surviving.has_errors(), "{surviving:?}");
    for index in [2, 1, 3, 0, 2] {
        let mut fresh = file.clone();
        let span = fresh.omit.remove(index);
        let mut expected = Diagnostics::new();
        let program = crate::analyse(&[fresh], &mut expected);
        assert!(expected.has_errors(), "item {index}");
        if index == 1 {
            assert!(
                program.modules[0]
                    .tests
                    .iter()
                    .any(|test| test.documentation_example)
            );
            // TST-4: the fence itself must reject the non-bool assertion.
            let fence = file.examples[0].test.span();
            assert!(expected.as_slice().iter().any(|d| {
                d.code.as_str() == codes::TYPE_MISMATCH
                    && fence.start <= d.primary.span.start
                    && d.primary.span.end <= fence.end
            }));
        }
        let mut actual = Diagnostics::new();
        checks.check(Location::new(file.file, span), &mut actual);
        assert_eq!(actual.as_slice(), expected.as_slice(), "item {index}");
    }
}

#[test]
fn a_test_indexes_its_helpers_as_node_at_scans_them() {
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
    // The comment is a token of the declaration: `node_at` over it finds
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

/// EXPR-17: the surviving entry of a list comprehension is in the iterator's scope.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow test")]
#[test]
fn a_missing_comprehension_domain_keeps_the_entry_bound() {
    let text = "module demo\nconst fn f() -> list<i64> => [for item in : item]\n";
    let mut sources = SourceMap::new();
    let demo = parsed(&mut sources, "demo.hgl", text);
    let file = demo.file;
    let mut files = vec![demo];
    files.extend(
        crate::CORE_FILES
            .iter()
            .map(|(name, text)| parsed(&mut sources, name, text)),
    );
    let mut diagnostics = Diagnostics::new();
    let program = crate::analyse(&files, &mut diagnostics);
    assert!(program.core().is_some());
    let store = &program.body_tree;
    let owner = store.files[0].items[0];
    let body = store.owner(owner);
    let (domain, binders, entry) = body
        .terms
        .iter()
        .find_map(|term| match term {
            Term::Iterate {
                domain,
                binders,
                body,
                collect: CollectionMode::List,
                ..
            } => Some((domain, binders, body)),
            _ => None,
        })
        .expect("the list comprehension");
    assert_eq!(
        body.origin(domain.at).form,
        WrittenForm::Missing,
        "{diagnostics:?}"
    );
    let start = text.rfind("item").expect("the entry") as u32;
    assert_eq!(body.origin(entry.at).span, Span::new(start, start + 4));
    let binder = binders[0].name.as_ref().expect("the iteration name");
    let module = program.module("demo").expect("the module");
    assert_eq!(
        module.bindings.get(&super::TermKey::new(owner, entry.term)),
        Some(&crate::Binding::Local {
            at: Location::new(file, binder.span),
            kind: crate::LocalKind::Iteration,
        })
    );
    assert!(
        diagnostics.as_slice().iter().all(|diagnostic| {
            diagnostic.primary.file != file
                || diagnostic.code != Code::Catalogued(codes::NAME_UNKNOWN)
        }),
        "{diagnostics:?}"
    );
}

/// EXPR-17: a list comprehension's domain is read in the enclosing scope,
/// where the missing entry after the colon leaves it alone (#1544). Core
/// backs the analysis, so this stays with the missing-domain control above.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow test")]
#[test]
fn a_missing_comprehension_entry_keeps_the_domain_in_the_enclosing_scope() {
    let analysed = |text: &str| {
        let mut sources = SourceMap::new();
        let demo = parsed(&mut sources, "demo.hgl", text);
        let mut files = vec![demo];
        files.extend(
            crate::CORE_FILES
                .iter()
                .map(|(name, text)| parsed(&mut sources, name, text)),
        );
        let mut diagnostics = Diagnostics::new();
        let program = crate::analyse(&files, &mut diagnostics);
        (files[0].file, program, diagnostics)
    };

    // The domain is the parameter `rows`, not the iteration's `item`.
    let text = "module demo\nconst fn f(rows: list<i64>) -> list<i64> => [for item in rows: ]\n";
    let (file, program, diagnostics) = analysed(text);
    let store = &program.body_tree;
    let owner = store.files[0].items[0];
    let body = store.owner(owner);
    let (domain, entry) = body
        .terms
        .iter()
        .find_map(|term| match term {
            Term::Iterate {
                domain,
                body,
                collect: CollectionMode::List,
                ..
            } => Some((domain, body)),
            _ => None,
        })
        .expect("the list comprehension");
    let use_at = text.rfind("rows").expect("the domain") as u32;
    assert_eq!(body.origin(domain.at).span, Span::new(use_at, use_at + 4));
    let parameter = text.find("rows").expect("the parameter") as u32;
    let module = program.module("demo").expect("the module");
    assert_eq!(
        module
            .bindings
            .get(&super::TermKey::new(owner, domain.term)),
        Some(&crate::Binding::Local {
            at: Location::new(file, Span::new(parameter, parameter + 4)),
            kind: crate::LocalKind::Parameter,
        }),
        "{diagnostics:?}"
    );
    // The entry is the empty one the missing child leaves after the colon.
    assert_eq!(body.origin(entry.at).form, WrittenForm::Missing);
    let colon = text.rfind(':').expect("the colon") as u32 + 1;
    assert_eq!(body.origin(entry.at).span, Span::empty(colon));

    // With no enclosing `item`, the domain's `item` is unknown: the iteration
    // name is not in scope in its own domain.
    let text = "module demo\nconst fn g() -> list<i64> => [for item in item: ]\n";
    let (file, program, diagnostics) = analysed(text);
    let domain_at = text.rfind("item").expect("the domain") as u32;
    assert!(
        diagnostics.as_slice().iter().any(|diagnostic| {
            diagnostic.code == Code::Catalogued(codes::NAME_UNKNOWN)
                && diagnostic.primary == Location::new(file, Span::new(domain_at, domain_at + 4))
        }),
        "{diagnostics:?}"
    );
    drop(program);
}

/// UNIT-1, UNIT-11: core's file, header and owner identities are independent
/// of both the number of user files and the path order of their modules.
#[test]
fn supplied_core_has_fixed_headers_and_owners() {
    let identities = |inputs: &[(&str, &str)]| {
        let mut sources = SourceMap::new();
        let mut files: Vec<_> = inputs
            .iter()
            .map(|&(name, text)| sources.add(name, text).unwrap())
            .collect();
        for (name, text) in crate::CORE_FILES {
            files.push(sources.add_supplied(name, text).unwrap());
        }
        let mut diagnostics = Diagnostics::new();
        let program = analyse_files(&sources, &files, &mut diagnostics);
        assert!(!diagnostics.has_errors(), "{diagnostics:?}");
        let store = &program.body_tree;
        let mut ids = Vec::new();
        for (index, (name, _)) in crate::CORE_FILES.iter().enumerate() {
            let file = files[inputs.len() + index];
            assert_eq!(file.supplied_index(), Some(index));
            let header = store.file_index(file).unwrap();
            assert_eq!(header, index);
            assert_eq!(sources.file(file).name(), *name);
            let owners: Vec<_> = store
                .owners
                .iter()
                .filter(|body| body.key.file as usize == header)
                .map(|body| {
                    let site = body.sites.at(Location::new(file, body.span())).unwrap();
                    (body.span(), site.owner)
                })
                .collect();
            ids.push((file, header, owners));
        }
        assert!(ids.iter().any(|(_, _, owners)| !owners.is_empty()));
        ids
    };
    let z = ("z.hgl", "module z\nstruct Last {}\n");
    let aaa = ("aaa.hgl", "module aaa\nstruct First {}\n");
    assert_eq!(identities(&[z]), identities(&[z, aaa]));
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
fn the_store_is_shared_across_threads() {
    let files = parsed_alone(GOLDENS[2].1);
    let program = crate::analyse(&files, &mut Diagnostics::new());
    let store: Arc<BodyStore> = program.body_tree;
    let shared = Arc::clone(&store);
    let owners = std::thread::spawn(move || shared.owners.len())
        .join()
        .expect("the thread reads the store");
    assert_eq!(owners, store.owners.len());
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

/// Resolution publishes what each reference is bound to, and what each
/// undecided `<…>` run was decided to be, by term as well as by
/// location (#1438): the two agree, use for use and decision for
/// decision, both GEN-14 decisions and an unresolved name included.
#[test]
fn resolution_publishes_bindings_and_decisions_by_term_key() {
    let text = concat!(
        "module demo\n",
        "struct Box<T> { value: T }\n",
        "const fn same<T>(value: T) -> T => value\n",
        "const fn less(a: bool, b: bool) -> bool => a\n",
        "const fn boxed(x: i64) -> Box<i64> {\n",
        "    let y = same<i64>(x)\n",
        "    return Box<i64>(value: y)\n",
        "}\n",
        "const fn compared(a: i64, b: i64, c: i64) -> bool => less(a<b, c>(a))\n",
        "const fn chosen(a: i64, b: i64) -> bool => less(same<a, b>(a))\n",
        "const fn constructed(a: i64) -> i64 => same<Box<i64>>(Box(value: a)).value\n",
        "const fn unknown() -> i64 => missing\n",
        "const fn grouped(a: i64) -> i64 => (a)\n",
    );
    let mut sources = SourceMap::new();
    let files = vec![parsed(&mut sources, "fixture.hgl", text)];
    let mut diagnostics = Diagnostics::new();
    let program = crate::analyse(&files, &mut diagnostics);
    // The store is built the same way every time: its sites are the
    // ones the analysis keyed by.
    let built = build(&files);
    let module = program.module("demo").expect("the module");

    // Each use by location is one use by site, of the same binding, at
    // a reference whose name is written there.
    assert_eq!(module.uses.len(), module.bindings.len());
    for used in &module.uses {
        let found = module.bindings.iter().find(|(key, binding)| {
            let body = &built.owners[key.owner().index()];
            let Term::Ref(super::terms::NameKey::Lexical(path)) = &body.terms[key.term().index()]
            else {
                return false;
            };
            *binding == &used.binding
                && path
                    .iter()
                    .any(|token| Location::new(files[0].file, token.span) == used.at)
        });
        assert!(found.is_some(), "no term key for `{}`", used.name);
    }
    // Nothing binds `missing`: it is in neither table.
    assert!(module.uses.iter().all(|used| used.name != "missing"));
    assert!(
        module
            .prelude_names
            .iter()
            .any(|name| name.name == "missing")
    );

    // Each decision by location is one by site, at its selection.
    assert_eq!(module.decisions.len(), module.decided.len());
    for decision in &module.decisions {
        let found = module.decided.iter().find(|(key, constructor)| {
            let body = &built.owners[key.owner().index()];
            let Term::Select { arms, .. } = body.term(key.term()) else {
                return false;
            };
            let site = arms[0].at;
            Location::new(files[0].file, body.origin(site).span) == decision.at
                && **constructor == decision.constructor
                && module.decided(
                    key.owner(),
                    super::Use {
                        term: key.term(),
                        at: site,
                    },
                ) == decision.constructor
        });
        assert!(
            found.is_some(),
            "no term key for the decision at {:?}",
            decision.at
        );
    }
    let decided: Vec<Option<bool>> = module.decisions.iter().map(|d| d.constructor).collect();

    // A reader that holds a use through a wrapper keys by its term, and
    // finds what the reference is bound to: `(a)` is the term of `a`.
    let (owner, body) = built
        .owners
        .iter()
        .enumerate()
        .find(|(_, body)| {
            body.declaration
                .name
                .as_ref()
                .is_some_and(|name| &*name.text == "grouped")
        })
        .expect("the owner of `grouped`");
    let Some(Term::Region {
        tail: Some(tail), ..
    }) = body
        .root(super::owner::Slot::Body)
        .map(|root| body.term(root.term))
    else {
        panic!("an arrow body");
    };
    assert_eq!(body.origin(tail.at).form, WrittenForm::Paren);
    assert!(matches!(
        program.binding_of(super::owner::OwnerId(owner as u32), *tail),
        Some(crate::Binding::Local { .. })
    ));
    assert!(decided.contains(&Some(true)), "{decided:?}");
    assert!(decided.contains(&Some(false)), "{decided:?}");
}

/// UNIT-10, UNIT-13, GEN-8 and GEN-14: a second type read must not
/// need the resolver's ordered output lists.
/// File order is deliberately different from assembled module order.
#[test]
fn types_and_calls_read_only_the_published_term_bindings() {
    let mut sources = SourceMap::new();
    let files = [
        parsed(
            &mut sources,
            "z.hgl",
            concat!(
                "module z\n",
                "use a as lib\n",
                "const fn f<T>(x: T) -> T => lib::same<T>(x)\n",
                "const fn sized(x: list<i64, lib::size>) -> i64 => 1\n",
            ),
        ),
        parsed(
            &mut sources,
            "a.hgl",
            concat!(
                "module a\n",
                "const base: i64 = 2\n",
                "export const size: i64 = base\n",
                "export const fn same<T>(x: T) -> T => x\n",
            ),
        ),
    ];
    let mut diagnostics = Diagnostics::new();
    let mut program = crate::analyse(&files, &mut diagnostics);
    assert!(!diagnostics.has_errors(), "{diagnostics:?}");
    let module = program.module("z").expect("the consumer");
    let written = module.written.clone();
    let calls = module.call_arguments.clone();
    assert!(!written.is_empty());
    assert_eq!(calls.len(), 1);
    // GEN-14: the named argument admits both readings. This call needs
    // the published decision even after the legacy list is cleared.
    assert_eq!(module.decisions.len(), 1);
    assert_eq!(module.decisions[0].constructor, Some(true));
    for module in &mut program.modules {
        module.uses.clear();
        module.decisions.clear();
        module.written.clear();
        module.call_arguments.clear();
    }
    crate::read::read(&mut program, &mut diagnostics);
    assert!(!diagnostics.has_errors(), "{diagnostics:?}");
    let reread = program.module("z").expect("the consumer");
    assert_eq!(reread.written, written);
    assert_eq!(reread.call_arguments, calls);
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

/// The files of `text` alone, for a second verification.
fn parsed_alone(text: &str) -> Vec<ParsedFile> {
    let mut sources = SourceMap::new();
    vec![parsed(&mut sources, "fixture.hgl", text)]
}

/// A clause reference resolution binds: its name, its token's start
/// and its binding.
type Bound = (String, u32, crate::Binding);

/// Builds and analyses an operator whose callable parameter is
/// `callable` and whose pack has the clause `clause`. Gives the names of
/// the references made at the clause, the roles of the pack's inputs,
/// each clause reference resolution binds, and the text.
fn pack_clause(callable: &str, clause: &str) -> (Vec<String>, Vec<Role>, Vec<Bound>, String) {
    let text = format!(
        concat!(
            "module m\n",
            "operator each_slot<R, ...Ps, ...As, const key: str = \"key\", const index: str = \"index\">(\n",
            "    {callable}: fn(...{{Ps}}) -> R,\n",
            "    args: ...{{As {clause}}},\n",
            ") -> list<R>\n",
        ),
        callable = callable,
        clause = clause
    );
    let (_, built) = built(&text);
    let body = &built.owners[0];
    assert_eq!(super::clean::faults(&built), Vec::new(), "{clause}");
    let names: Vec<String> = body
        .terms
        .iter()
        .enumerate()
        .filter(|(index, _)| body.origin(body.term_sites[*index]).form == WrittenForm::PackFor)
        .filter_map(|(_, term)| match term {
            Term::Ref(super::terms::NameKey::Lexical(path)) => Some(path[0].text.to_string()),
            _ => None,
        })
        .collect();
    let pack = body
        .terms
        .iter()
        .find_map(|term| match term {
            Term::Apply {
                head: Head::Primitive(Primitive::Type(super::terms::TypeConstructor::Pack)),
                inputs,
            } if inputs.len() > 1 => Some(inputs.clone()),
            _ => None,
        })
        .expect("a pack type with a clause");
    let roles: Vec<Role> = pack.iter().map(|input| input.role.clone()).collect();

    let mut sources = SourceMap::new();
    let files = vec![parsed(&mut sources, "fixture.hgl", &text)];
    let mut diagnostics = Diagnostics::new();
    let program = crate::analyse(&files, &mut diagnostics);
    let module = program.module("m").expect("the module");
    let mut bound: Vec<Bound> = module
        .bindings
        .iter()
        .filter(|(key, _)| key.owner() == super::owner::OwnerId(0))
        .filter(|(key, _)| body.origin(body.term_site(key.term())).form == WrittenForm::PackFor)
        .filter_map(|(key, binding)| match body.term(key.term()) {
            Term::Ref(super::terms::NameKey::Lexical(path)) => Some((
                path[0].text.to_string(),
                path[0].span.start,
                binding.clone(),
            )),
            _ => None,
        })
        .collect();
    bound.sort_by_key(|(_, start, _)| *start);
    (names, roles, bound, text)
}

#[test]
fn a_pack_clause_lowers_its_callable_and_each_key_to_a_reference() {
    use Operand::{ElementType, Excluded, For};
    // FN-8, FN-19: the callable and each excluded key are references
    // made at the clause (designer finding 6 on #1437), and resolution
    // binds each by its term: the callable to the parameter, the keys to
    // the generic value parameters.
    let (names, roles, bound, text) = pack_clause("f", "for f without key, index");
    assert_eq!(names, ["f", "key", "index"]);
    assert_eq!(
        roles,
        [ElementType, For, Excluded, Excluded].map(Role::Operand)
    );
    let clause = text.find("for f").expect("the clause") as u32;
    let starts: Vec<(&str, u32)> = bound
        .iter()
        .map(|(name, start, _)| (name.as_str(), *start))
        .collect();
    assert_eq!(
        starts,
        [
            ("f", clause + 4),
            ("key", clause + 14),
            ("index", clause + 19)
        ]
    );
    assert!(matches!(
        bound[0].2,
        crate::Binding::Local {
            kind: crate::LocalKind::Parameter,
            ..
        }
    ));

    // LEX-10: `without` is a contextual word. The name after `for` is the
    // callable whatever its spelling; only the word after the callable
    // separates the keys.
    let (names, roles, bound, text) = pack_clause("without", "for without without key, index");
    assert_eq!(names, ["without", "key", "index"]);
    assert_eq!(
        roles,
        [ElementType, For, Excluded, Excluded].map(Role::Operand)
    );
    let callable = text.find("for without").expect("the clause") as u32 + 4;
    assert_eq!(bound[0].0, "without");
    assert_eq!(bound[0].1, callable);
    let parameter = text.find("without: fn").expect("the parameter") as u32;
    assert!(
        matches!(
            &bound[0].2,
            crate::Binding::Local {
                kind: crate::LocalKind::Parameter,
                at,
            } if at.span.start == parameter
        ),
        "{bound:?}"
    );
    assert_eq!(bound.len(), 3, "{bound:?}");

    let (names, roles, bound, _) = pack_clause("without", "for without");
    assert_eq!(names, ["without"]);
    assert_eq!(roles, [ElementType, For].map(Role::Operand));
    assert_eq!(bound.len(), 1, "{bound:?}");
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

/// The `in` that ends a loop's names is told by where it stands, so a
/// bound name can be spelled `in` (LEX-10): its use finds the binder, in
/// a comprehension, a statement loop and a quantifier.
#[test]
fn a_binder_named_in_is_bound() {
    // Each line binds the first `in` it writes and ends in a use of it.
    let forms = [
        "const fn comprehended(xs: list<i64>) -> list<i64> => [for in in xs: in]",
        "const fn looped(xs: list<i64>) { for key, in in xs { assert in == key } }",
        "const fn quantified<...Ts>(...values: Ts) -> i64 requires each in in Ts { in is Shape } => 1",
    ];
    let words = |line: &str| -> Vec<usize> {
        line.match_indices("in")
            .map(|(at, _)| at)
            .filter(|&at| {
                let word = |byte: u8| byte.is_ascii_alphanumeric() || byte == b'_';
                let bytes = line.as_bytes();
                (at == 0 || !word(bytes[at - 1])) && !bytes.get(at + 2).copied().is_some_and(word)
            })
            .collect()
    };
    for line in forms {
        let text = format!("module demo\n{line}\n");
        let mut sources = SourceMap::new();
        let files = vec![parsed(&mut sources, "fixture.hgl", &text)];
        let mut diagnostics = Diagnostics::new();
        let program = crate::analyse(&files, &mut diagnostics);
        let module = program.module("demo").expect("the module");
        let start = "module demo\n".len();
        let found = words(line);
        let at = |offset: usize| {
            let from = (start + offset) as u32;
            Location::new(files[0].file, Span::new(from, from + 2))
        };
        // The last `in` written is the use; the first is the binder.
        let used = at(*found.last().expect("a use"));
        let binding = module
            .uses
            .iter()
            .find(|each| each.at == used)
            .map(|each| &each.binding);
        assert!(
            matches!(binding, Some(crate::Binding::Local { at: bound, .. }) if *bound == at(found[0])),
            "{line}: {binding:?}"
        );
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

/// UNIT-14 keeps the first of two applications with the same path.
/// Both parsed files share one tree (#1469). UNIT-10, UNIT-13 and TYPE-18
/// must use the retained file's bindings despite the duplicate input.
#[test]
fn constant_reads_use_the_retained_application() {
    use crate::constant::{Constants, Scope};
    use crate::types::ConstantValue;

    let text = concat!(
        "application demo\n",
        "const size: i64 = 2\n",
        "const fn pick<const N: i64>() -> i64 => N\n",
        "const direct: Type = type(size)\n",
        "const labelled: Type = type(pick(N: size))\n",
    );
    let mut sources = SourceMap::new();
    let first = parsed(&mut sources, "first.hgl", text);
    let second = ParsedFile {
        file: sources.add("second.hgl", text).expect("a source file"),
        ..first.clone()
    };
    let files = [first, second];
    let mut diagnostics = Diagnostics::new();
    let program = crate::analyse(&files, &mut diagnostics);
    let file = files[0].file;
    assert_eq!(program.module("demo").unwrap().files[0].file, file);
    let read = |name: &str| {
        let owner = program
            .module("demo")
            .unwrap()
            .lookup(name)
            .next()
            .unwrap()
            .owner
            .unwrap();
        let body = program.body_tree.owner(owner);
        let (id, _) = body
            .written_subtree(body.at)
            .find(|(_, origin)| {
                origin.form == WrittenForm::Name
                    && program.source(file).unwrap().slice(origin.span) == "size"
            })
            .expect("a use of size");
        (owner, body.use_at(id).unwrap())
    };
    let (direct, labelled) = (read("direct"), read("labelled"));
    let scope = Scope {
        program: &program,
        file,
        parameter: &|_| None,
        arguments: &[],
        type_packs: &[],
        constants: &Constants::default(),
    };
    let value = crate::constant::read(direct, None, &scope);
    let typed = crate::constant::typed(labelled, None, &scope).map(|read| read.value);
    // GEN-8: the labelled generic argument needs the constant's value
    // even inside a cold type query.
    let cold = |(owner, used)| {
        crate::constant::is_unevaluated_type_query_use(
            &program,
            owner,
            program.body_tree.owner(owner),
            used,
        )
    };
    let queries = (cold(direct), cold(labelled));
    assert!(
        matches!(value, Ok(ConstantValue::Int(2))),
        "{value:?}, {typed:?}, {queries:?}"
    );
    assert!(matches!(typed, Ok(ConstantValue::Int(2))), "{typed:?}");
    assert_eq!(queries, (true, false));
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

/// #1653: the analysed program can outlive its parser inputs and move
/// to another thread. Check the four written views after dropping them.
#[test]
fn program_owns_its_written_views_without_parser_inputs() {
    fn assert_send<T: Send>() {}
    assert_send::<crate::Program>();
    for text in [GOLDENS[1].1, GOLDENS[5].1] {
        let program = crate::analyse(&parsed_alone(text), &mut Diagnostics::new());
        let module = &program.modules[0];
        let part = module.files[0].written(&program);
        assert!(program.slice(part.path).is_some());
        for declaration in &module.declarations {
            let header = declaration.written(&program).item.header;
            assert!(declaration.written_slice(&program, header).is_some());
        }
        for test in &module.tests {
            let header = test.written(&program).item.header;
            assert!(test.written_slice(&program, header).is_some());
        }
        for statement in &module.store {
            if let Some(config) = statement.written(&program).run_config {
                assert!(config.name_end <= statement.span().end);
            }
        }
    }
}

/// UNIT-10, GEN-8: missing facts are optional. A use without its store
/// breaks the typing invariant before either lookup can return a fact.
#[test]
fn lexical_lookups_require_the_store() {
    let owner = super::OwnerId(0);
    let used = super::Use {
        term: super::TermId(0),
        at: super::OriginId(0),
    };
    assert!(
        std::panic::catch_unwind(|| {
            crate::Program::default().binding_of(owner, used);
        })
        .is_err()
    );
    assert!(
        std::panic::catch_unwind(|| {
            crate::Program::default().written_of(owner, used);
        })
        .is_err()
    );
}

/// TYPE-18, GEN-17: a cold declaration query can read a pack in
/// another module before the body pass indexes its lexical records.
#[test]
fn cold_pack_queries_do_not_rebuild_the_callee_index() {
    let mut sources = SourceMap::new();
    let files = [
        parsed(
            &mut sources,
            "lib.hgl",
            concat!(
                "module lib\n",
                "export const fn positional<...Ts>(items: ...Ts) -> i64 => 1\n",
                "const fn unrelated(x: i64) -> i64 => x\n",
            ),
        ),
        parsed(
            &mut sources,
            "m.hgl",
            concat!(
                "module m\nuse lib as l\n",
                "struct Tagged<const K: Type> { value: i64 }\n",
                "struct Query {\n",
                "    first: Tagged<type(l::positional<i64>(1))>\n",
                "    second: Tagged<type(l::positional<i64>(2))>\n",
                "}\n",
            ),
        ),
    ];
    let mut diagnostics = Diagnostics::new();
    crate::values::INDEX_BUILDS.set(0);
    let program = crate::analyse(&files, &mut diagnostics);
    assert!(diagnostics.as_slice().is_empty(), "{diagnostics:?}");
    assert_eq!(crate::values::INDEX_BUILDS.get(), program.modules.len());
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

/// Include runnable fences and Core, keeping diagnostics in publication order.
fn typed_diagnostics(source: &str) -> Diagnostics {
    let mut sources = SourceMap::new();
    let mut files = vec![parsed(&mut sources, "m.hgl", source)];
    for &(name, text) in crate::CORE_FILES.iter() {
        files.push(parsed(&mut sources, name, text));
    }
    let mut diagnostics = Diagnostics::new();
    crate::analyse(&files, &mut diagnostics);
    diagnostics
}

const PICK: &str = concat!(
    "module m\n",
    "operator pick<T>(x: T) -> i64\n",
    "impl const fn pick(x: list<i64, 2>) -> i64 => 1\n",
    "impl const fn pick(x: set<i64>) -> i64 => 2\n",
);

#[test]
fn sequence_warning_in_cold_test_query() {
    // GEN-19 probes the name before rejecting it. TYPE-18 has a test
    // owner for GEN-5 suppression even without a declaration.
    let source = format!("{PICK}test probe {{ let v = getattr_(0, type(pick([1,2]))) }}\n");
    let diagnostics = typed_diagnostics(&source);
    let codes: Vec<_> = diagnostics
        .as_slice()
        .iter()
        .map(|d| d.code.as_str())
        .collect();
    assert_eq!(
        codes,
        ["operator.no_candidate", "operator.sequence_reading"]
    );
}

#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow test")]
#[test]
fn sequence_warning_in_example_uses_mapped_text() {
    // SDOC-9, GEN-5: the span covers the Markdown, the binding spells HGL.
    let source = format!(
        "{PICK}/**\nExamples:\n    > ~~~hgl\n    > let x = pick([\n    >     1, 2\n    > ])\n    > ~~~\n*/\nexport const fn helper() -> i64 => 1\n"
    );
    let diagnostics = typed_diagnostics(&source);
    let [warning] = diagnostics.as_slice() else {
        panic!("{:?}", diagnostics.as_slice())
    };
    let span = warning.primary.span;
    assert_eq!(
        &source[span.start as usize..span.end as usize],
        "[\n    >     1, 2\n    > ]"
    );
    assert!(
        warning.notes[0].contains("let members: set<i64> = [\n          1, 2\n      ]"),
        "{warning:?}"
    );
}

#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow test")]
#[test]
fn result_label_in_runnable_example() {
    // SDOC-9, ERR-2: quote the argument label and mark it in the comment.
    let source = concat!(
        "module m\n/**\nExamples:\n    > ~~~hgl\n",
        "    > let whole: result<i64, str> = err(written_label: \"x\")\n",
        "    > ~~~\n*/\nexport const fn helper() -> i64 => 1\n"
    );
    let diagnostics = typed_diagnostics(source);
    let [report] = diagnostics.as_slice() else {
        panic!("{:?}", diagnostics.as_slice())
    };
    assert_eq!(report.code, Code::Catalogued(codes::ARGUMENT_UNKNOWN));
    assert!(report.message.contains("`written_label`"), "{report:?}");
    let span = report.primary.span;
    assert_eq!(
        &source[span.start as usize..span.end as usize],
        "written_label"
    );
}

#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow test")]
#[test]
fn sequence_warning_in_grouped_block_tail() {
    // CTRL-10, EXPR-1, GEN-5: warn at the literal inside both wrappers.
    let source = format!("{PICK}const fn tail() -> i64 => pick({{ ([1,2]) }})\n");
    let diagnostics = typed_diagnostics(&source);
    let [warning] = diagnostics.as_slice() else {
        panic!("{:?}", diagnostics.as_slice())
    };
    let span = warning.primary.span;
    assert_eq!(&source[span.start as usize..span.end as usize], "[1,2]");
    assert!(warning.notes[0].contains("let members: set<i64> = [1,2]"));
}

#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow test")]
#[test]
fn cold_sizes_in_reverse_sibling_order() {
    // TYPE-10, TYPE-18: the size stack pops the arm before its condition.
    let source = concat!(
        "module m\nconst fn pick<T>() -> bool => true\n",
        "const fn tagged<const K: Type>() -> i64 => 3\n",
        "instantiate tagged<type(if pick<list<i64, 6us // 2>>() { ",
        "pick<list<i64, 8us // 2>>() } else { true })>\n",
    );
    let diagnostics = typed_diagnostics(source);
    let starts: Vec<_> = diagnostics
        .as_slice()
        .iter()
        .map(|d| d.primary.span.start as usize)
        .collect();
    assert_eq!(
        starts,
        [source.rfind("//").unwrap(), source.find("//").unwrap()]
    );
}

#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow test")]
#[test]
fn cold_sizes_in_compound_place_checked_once() {
    // TYPE-10, TYPE-18, EXPR-15: both uses of the LHS share a single size.
    let source = concat!(
        "module m\nconst fn pick<T>() -> i64 => 0\n",
        "const fn tagged<const K: Type>() -> i64 => 3\n",
        "instantiate tagged<type({ var xs = [1,2]\n",
        " xs[pick<list<i64, 9us // 2>>()] += 1\n xs })>\n",
    );
    let diagnostics = typed_diagnostics(source);
    let [error] = diagnostics.as_slice() else {
        panic!("{:?}", diagnostics.as_slice())
    };
    assert_eq!(
        error.primary.span.start as usize,
        source.find("//").unwrap()
    );
}

// EXPR-7: cross-file and discarded lambda fixtures need the parser.
mod dependent_indices {
    use hgl_diagnostics::Diagnostics;
    use hgl_parser::{Entry, HasSpan, Limits, parse};
    use hgl_source::SourceMap;

    use crate::values::has_dependent_index;
    use crate::{ParsedFile, Program, analyse};

    fn contains_span(outer: hgl_source::Span, inner: hgl_source::Span) -> bool {
        outer.start <= inner.start && inner.end <= outer.end
    }

    fn analyse_module(source: &str) -> Program {
        let mut sources = SourceMap::new();
        let mut diagnostics = Diagnostics::new();
        let file = sources.add("m.hgl", source).unwrap();
        let tokens = hgl_lexer::lex(&sources, file, &mut diagnostics);
        let tree = parse(
            &sources,
            file,
            &tokens,
            Entry::SourceFile,
            Limits::default(),
            &mut diagnostics,
        );
        analyse(&[ParsedFile::new(file, &tree)], &mut diagnostics)
    }

    fn dependent_index_for(program: &Program, name: &str) -> bool {
        let unit = &program.modules[0];
        let position = unit
            .declarations
            .iter()
            .position(|declaration| declaration.name == name)
            .unwrap_or_else(|| panic!("missing declaration `{name}`"));
        let body = unit.bodies[position]
            .as_ref()
            .unwrap_or_else(|| panic!("missing body for `{name}`"));
        has_dependent_index(program, (0, position), body)
    }

    #[test]
    fn discarded_callbacks_avoid_module_scans() {
        // FN-7, EXPR-7: skip evidence for an unindexed callback and
        // bound the lookup to the indexed callback's own lexical sites.
        // A graph discards a direct call's body; value code closes it.
        let program = analyse_module(concat!(
            "module m\n",
            "fn plain<T>(src: T?) -> i64 => (fn(i: i64) => i)(0)\n",
            "fn indexed<T>(xs: list<i64>) -> i64 => (fn(i: i64) => xs[i])(0)\n",
        ));
        for (name, expected) in [("plain", 0), ("indexed", 2)] {
            crate::lookup::LEXICAL_LOOKUPS.set(0);
            assert!(!dependent_index_for(&program, name));
            assert_eq!(crate::lookup::LEXICAL_LOOKUPS.get(), expected, "{name}");
        }
    }

    /// FN-7, GEN-7: a direct call in value code whose result has no known
    /// type, one whose body gives a bare `null`, is not closed into its
    /// callee, so the selection its body deferred to the instance is
    /// taken back with it; one with a result keeps its own, as the plain
    /// call does (#1923).
    #[test]
    fn a_direct_call_that_is_not_closed_keeps_no_selection() {
        let program = analyse_module(concat!(
            "module m\n",
            "operator pick<T>(x: T) -> T\n",
            "impl const fn pick(x: i64) -> i64 => x\n",
            "impl const fn pick(x: str) -> str => x\n",
            "const fn rejected<T>(x: T) -> i64 requires T in {i64, str} {\n",
            "    (fn(v: T) { pick(v)\nnull })(x)\n",
            "    return 0\n",
            "}\n",
            "const fn kept<T>(x: T) -> T requires T in {i64, str} => (fn(v: T) -> T => pick(v))(x)\n",
            "const fn plain<T>(x: T) -> T requires T in {i64, str} => pick(x)\n",
        ));
        let unit = &program.modules[0];
        for (name, expected) in [("rejected", 0), ("kept", 1), ("plain", 1)] {
            let position = unit
                .declarations
                .iter()
                .position(|declaration| declaration.name == name)
                .unwrap_or_else(|| panic!("missing declaration `{name}`"));
            assert_eq!(unit.selecting[position].len(), expected, "{name}");
        }
    }

    /// FN-7, EXPR-15: each compound place has two incoming edges. Neither
    /// walk should revisit its index, even when it holds another update.
    #[test]
    fn discarded_lambda_visits_each_compound_place_once() {
        let mut update = "xs[0] += 1".to_owned();
        for depth in 1..=8 {
            let program = analyse_module(&format!(
                "module m\nconst fn probe<T>(unused: T) -> i64 {{\n\
                 let f = fn() -> i64 {{\nvar xs = [1, 2]\n{update}\nreturn 0\n}}\nreturn 0\n}}\n"
            ));
            let owner = program.modules[0].declarations[0].typing_owner();
            let tree = program.body_tree.owner(owner);
            let all = crate::body::walk::reached(tree, crate::body::walk::roots(tree));
            let inside = all.iter().filter(|term| term.in_lambda).count();
            assert!(inside > depth);
            crate::values::INDEX_VISITS.set((0, 0));
            assert!(!dependent_index_for(&program, "probe"));
            assert_eq!(
                crate::values::INDEX_VISITS.get(),
                (all.len(), inside + 1),
                "depth {depth}"
            );
            update = format!("xs[{{\n{update}\n0\n}}] += 1");
        }
    }

    /// FN-7, TYPE-18: the lambda parameter shadows the outer generic local
    /// and a cold operand contributes no evidence of a capture.
    #[test]
    fn discarded_lambda_prunes_cold_and_shadowed_captures() {
        let program = analyse_module(concat!(
            "module m\n",
            "const fn shadow<T>(i: T, xs: list<i64>) -> i64 => (fn(i: i64) => xs[i])(0)\n",
            "const fn cold<T>(i: T, xs: list<i64>) -> i64 => (fn() -> i64 {\n",
            "    let t = type(i)\n    return xs[0]\n})()\n",
        ));
        for name in ["shadow", "cold"] {
            assert!(!dependent_index_for(&program, name), "{name}");
        }
    }

    #[test]
    fn anonymous_dependent_index_detection_stays_narrow() {
        let program = analyse_module(concat!(
            "module m\n",
            "operator build<T>() -> T\n",
            "impl const fn build<T>() -> bool requires T == bool => false\n",
            "const fn make_opt<T>() -> T? => null\n",
            "const fn apply_one(f: const fn(i64) -> i64, x: i64) -> i64 => f(x)\n",
            "const fn close_over<T>(src: T?) -> i64 => (fn(i: i64) => src[i])(0)\n",
            "const fn passed_arg<T>(src: T?) -> i64 => (fn(p) => p[0])(src)\n",
            "const fn typed_param<T>(x: T) -> i64 {\n",
            "    let f = fn(p: T?) => p[0]\n",
            "    return 0\n",
            "}\n",
            "const fn grouped_unused<T>(src: T?) -> i64 {\n",
            "    let f = (fn(i: i64) => src[i])\n",
            "    return 0\n",
            "}\n",
            "const fn grouped_statement<T>(src: T?) -> i64 {\n",
            "    (fn(i: i64) => src[i])\n",
            "    return 0\n",
            "}\n",
            "const fn unused_captured<T>(src: T?) -> i64 {\n",
            "    let f = fn(i: i64) => src[i]\n",
            "    return 0\n",
            "}\n",
            "const fn retained_dependent<T>(src: T?) -> i64 => apply_one(fn(i: i64) => src[i], 0)\n",
            "fn graph_close<T>(src: T?) -> i64 => (fn(i: i64) => src[i])(0)\n",
            "fn graph_passed<T>(src: T?) -> i64 => (fn(p) => p[0])(src)\n",
            "fn graph_nested<T>(src: T?) -> i64 => (fn(i: i64) => (fn(j: i64) => src[i + j])(0))(0)\n",
            "fn call_produced_operator<T>(i: i64) -> i64 requires T == bool => (fn() -> i64 => build<T>()[i])()\n",
            "const fn call_produced_nullable<T>() -> i64 => (fn() -> i64 => make_opt<T>()[0])()\n",
            "const fn unrelated_concrete<T>(x: T, xs: list<i64>) -> i64 => (fn(i: i64) => xs[i])(0)\n",
            "fn graph_concrete<T>(x: T, xs: list<i64>) -> i64 => (fn(i: i64) => xs[i])(0)\n",
            "const fn concrete_generic_call<T>(x: T) -> i64 => (fn() -> i64 => make_opt<list<i64>>()[0])()\n",
            "const fn concrete_with_inner_typeof<T>(xs: list<i64>) -> i64 => (fn(i: i64) -> i64 {\n",
            "    let _t = type(make_opt<T>())\n",
            "    return xs[i]\n",
            "})(0)\n",
            "const fn retained_concrete<T>(x: T, xs: list<i64>) -> i64 => apply_one(fn(i: i64) => xs[i], 0)\n",
            "const fn static_bad<T>(x: T) -> i64 => (fn(b: bool) => b[0])(true)\n",
            "const fn no_index<T>(src: T?) -> i64 => (fn(i: i64) => i)(0)\n",
            "const fn unused_concrete<T>(x: T, xs: list<i64>) -> i64 {\n",
            "    let f = fn(i: i64) => xs[i]\n",
            "    return 0\n",
            "}\n",
            "const fn unused_untyped<T>(x: T) -> i64 {\n",
            "    let f = fn(p) => p[0]\n",
            "    return 0\n",
            "}\n",
            "const fn cold_typeof<T>(src: T?) -> Type => type((fn(i: i64) => src[i])(0))\n",
        ));

        for expected_true in [
            "close_over",
            "passed_arg",
            "typed_param",
            "unused_captured",
            "grouped_unused",
            "grouped_statement",
            "retained_dependent",
            "graph_close",
            "graph_passed",
            "graph_nested",
            "call_produced_operator",
            "call_produced_nullable",
        ] {
            assert!(
                dependent_index_for(&program, expected_true),
                "`{expected_true}` should need dependent-index rechecking"
            );
        }
        for expected_false in [
            "unrelated_concrete",
            "graph_concrete",
            "concrete_generic_call",
            "concrete_with_inner_typeof",
            "retained_concrete",
            "static_bad",
            "no_index",
            "unused_concrete",
            "unused_untyped",
            "cold_typeof",
        ] {
            assert!(
                !dependent_index_for(&program, expected_false),
                "`{expected_false}` should NOT trigger dependent-index rechecking"
            );
        }
    }

    #[test]
    fn anonymous_written_type_check_ignores_other_files_in_same_module() {
        let file_a = concat!(
            "module m\n",
            "const fn concrete_anon<T>(x: T, xs: list<i64>) -> i64 => (fn(i: i64) => xs[i])(0)\n",
        );
        let file_b = concat!(
            "module m part extra\n",
            "const fn f<T>() -> T? => null\n",
            "const fn g<T>(a: T?) -> T? => f<T>()\n",
        );
        let mut sources = SourceMap::new();
        let mut diagnostics = Diagnostics::new();
        let parsed: Vec<ParsedFile> = [("a.hgl", file_a), ("b.hgl", file_b)]
            .into_iter()
            .map(|(name, text)| {
                let file = sources.add(name, text).unwrap();
                let tokens = hgl_lexer::lex(&sources, file, &mut diagnostics);
                let tree = parse(
                    &sources,
                    file,
                    &tokens,
                    Entry::SourceFile,
                    Limits::default(),
                    &mut diagnostics,
                );
                ParsedFile::new(file, &tree)
            })
            .collect();
        let program = analyse(&parsed, &mut diagnostics);
        assert!(diagnostics.as_slice().is_empty(), "{diagnostics:?}");
        let unit = &program.modules[0];
        let position = unit
            .declarations
            .iter()
            .position(|declaration| declaration.name == "concrete_anon")
            .unwrap();
        let declared = &unit.declarations[position];
        let fn_span = parsed
            .iter()
            .find(|file| file.file == declared.at.file)
            .unwrap()
            .root
            .descendants()
            .find(|node| node.span() == declared.span())
            .unwrap()
            .descendants()
            .find(|node| node.kind() == hgl_parser::SyntaxKind::FnExpr)
            .unwrap()
            .span();
        // Verify another file in the same module has both a generic written type
        // and explicit generic call arguments whose byte offsets fall inside
        // `concrete_anon`'s `FnExpr` span.
        assert!(
            unit.written.iter().any(|written| {
                written.at.file != declared.at.file
                    && contains_span(fn_span, written.at.span)
                    && crate::declared::names_parameter(&written.ty)
            }),
            "test setup must place another file's generic written type within `fn_span`"
        );
        assert!(
            unit.call_arguments.iter().any(|call| {
                call.at.file != declared.at.file
                    && contains_span(fn_span, call.at.span)
                    && call.arguments.iter().any(|(_, argument)| {
                        matches!(
                            argument,
                            crate::types::Argument::Type(ty)
                                if crate::declared::names_parameter(ty)
                        )
                    })
            }),
            "test setup must place another file's generic call arguments within `fn_span`"
        );
        let body = unit.bodies[position].as_ref().unwrap();
        assert!(!has_dependent_index(&program, (0, position), body));
    }
}

// Parser fixtures for the call reader and dependent pack tests.
use crate::values::calls::tests::{ANONYMOUS_READS, PHASE_PROBES, PHASE_ROOTS};
use crate::{Program, analyse};

/// FN-4: count phase roots and probes in a pair call.
pub(crate) fn check_with_phase_count(body: &str) -> (Diagnostics, usize, usize) {
    let source = format!(
        "module m\n\
             const fn scale(value: i64) -> i64 => value * 2\n\
             fn scale(value: i64) -> i64 => value * 3\n{body}"
    );
    let mut sources = SourceMap::new();
    let mut diagnostics = Diagnostics::new();
    let file = sources.add("m.hgl", &source).unwrap();
    let tokens = hgl_lexer::lex(&sources, file, &mut diagnostics);
    let tree = parse(
        &sources,
        file,
        &tokens,
        Entry::SourceFile,
        Limits::default(),
        &mut diagnostics,
    );
    PHASE_PROBES.set(0);
    PHASE_ROOTS.set(0);
    ANONYMOUS_READS.set(0);
    analyse(&[ParsedFile::new(file, &tree)], &mut diagnostics);
    (diagnostics, PHASE_ROOTS.get(), PHASE_PROBES.get())
}

/// FN-4, FN-17: also count reads of anonymous functions under Core.
pub(crate) fn check_with_read_counts(body: &str) -> (Diagnostics, usize, usize, usize) {
    let (diagnostics, (roots, probes, reads)) = analyse_with_core(
        body,
        || {
            PHASE_PROBES.set(0);
            PHASE_ROOTS.set(0);
            ANONYMOUS_READS.set(0);
        },
        || (PHASE_ROOTS.get(), PHASE_PROBES.get(), ANONYMOUS_READS.get()),
    );
    (diagnostics, roots, probes, reads)
}

/// Analyse `module m` and `body` under Core on a thread with room for a
/// deep tree. The thread's own counters are reset by `reset` before the
/// analysis and read by `measure` after it.
pub(crate) fn analyse_with_core<R: Send + 'static>(
    body: &str,
    reset: fn(),
    measure: fn() -> R,
) -> (Diagnostics, R) {
    let source = format!("module m\n{body}");
    let limits = Limits {
        nesting: 512,
        tree_depth: 1024,
    };
    std::thread::Builder::new()
        .stack_size(crate::stack_size(limits))
        .spawn(move || {
            let mut sources = SourceMap::new();
            let mut diagnostics = Diagnostics::new();
            let mut trees = Vec::new();
            for (name, text) in crate::CORE_FILES {
                let file = sources.add(name, text).unwrap();
                let tokens = hgl_lexer::lex(&sources, file, &mut diagnostics);
                let tree = parse(
                    &sources,
                    file,
                    &tokens,
                    Entry::SourceFile,
                    limits,
                    &mut diagnostics,
                );
                trees.push((file, tree));
            }
            let file = sources.add("m.hgl", &source).unwrap();
            let tokens = hgl_lexer::lex(&sources, file, &mut diagnostics);
            let tree = parse(
                &sources,
                file,
                &tokens,
                Entry::SourceFile,
                limits,
                &mut diagnostics,
            );
            trees.push((file, tree));
            let parsed: Vec<_> = trees
                .iter()
                .map(|(file, tree)| {
                    let mut parsed = ParsedFile::new(*file, tree);
                    parsed.compiler_supplied = sources.file(*file).name().starts_with("<core>/");
                    parsed
                })
                .collect();
            reset();
            analyse(&parsed, &mut diagnostics);
            (diagnostics, measure())
        })
        .unwrap()
        .join()
        .unwrap()
}

/// FN-8: check the pack reflection fixture before inspecting its callback.
pub(crate) fn analyse_callback(source: &str) -> Program {
    let mut sources = SourceMap::new();
    let mut diagnostics = Diagnostics::new();
    let file = sources.add("callback.hgl", source).unwrap();
    let tokens = hgl_lexer::lex(&sources, file, &mut diagnostics);
    let tree = parse(
        &sources,
        file,
        &tokens,
        Entry::SourceFile,
        Limits::default(),
        &mut diagnostics,
    );
    let program = analyse(&[ParsedFile::new(file, &tree)], &mut diagnostics);
    assert!(diagnostics.as_slice().is_empty(), "{diagnostics:?}");
    program
}

/// GEN-6: a missing result leaves only an insertion site after the
/// arrow. The candidate name carries the contract error.
#[test]
fn missing_candidate_result_reports_the_name() {
    let source = "module m\noperator score<T>(v:T) -> i64\nimpl const fn score(v:list<i64, 1>)->\n";
    let mut sources = SourceMap::new();
    let input = parsed(&mut sources, "m.hgl", source);
    let mut diagnostics = Diagnostics::new();
    analyse(&[input], &mut diagnostics);
    let report = diagnostics
        .as_slice()
        .iter()
        .find(|report| report.code == Code::Catalogued(codes::IMPL_RESULT))
        .expect("GEN-6 missing candidate result");
    let start = source.rfind("score").unwrap() as u32;
    assert_eq!(report.primary.span, Span::new(start, start + 5));
}

/// GEN-7: invalidating one declaration's cached obligations leaves its
/// neighbour alone. A repeated read and a shared report site are distinct cases.
#[test]
fn deferred_reads_keep_their_uses_and_owners() {
    use crate::obligations::Entry;

    let program = analyse_callback(
        "module m\nconst fn a<T>(x: T) -> T => x\nconst fn b<T>(x: T) -> T => x\n",
    );
    let declarations = &program.modules[0].declarations;
    let first = declarations[0].typing_owner();
    let second = declarations[1].typing_owner();
    let store = &program.body_tree;
    let used = store.owner(first).root(super::Slot::Body).unwrap();
    let other = store.owner(second).root(super::Slot::Body).unwrap();
    let cached = program.obligations((0, 0));
    let untouched = program.obligations((0, 1));
    let at = declarations[0].at;
    program.defer_to_instances(first, (first, used), Entry::ResultUse, at);
    let updated = program.obligations((0, 0));
    assert!(!Arc::ptr_eq(&cached, &updated));
    assert!(Arc::ptr_eq(&untouched, &program.obligations((0, 1))));
    program.defer_to_instances(first, (first, used), Entry::ResultUse, declarations[1].at);
    assert!(Arc::ptr_eq(&updated, &program.obligations((0, 0))));
    program.defer_to_instances(second, (second, other), Entry::ResultUse, at);
    assert_eq!(program.deferred_uses(at).len(), 1);
    assert_eq!(program.deferred_in(first)[0].origin, (first, Some(used)));
    assert_eq!(program.deferred_in(second)[0].origin, (second, Some(other)));
}

/// GEN-7r, UNIT-8: each default needs its own check of the same callee
/// requirement. Reading either call again must reuse its obligation.
#[test]
fn deferred_reads_keep_distinct_selection_sites() {
    use crate::obligations::Entry;

    let program = analyse_callback(concat!(
        "module m\n",
        "operator pick<T>(x: T) -> i64\n",
        "@suppress_warning(\"requires.unused\")\n",
        "const fn need<T>() -> i64 requires pick(T) -> i64 => 1\n",
        "const fn f<U>(v: U, a: i64 = need<U>(), b: i64 = need<U>()) -> i64 => b\n",
    ));
    let declarations = &program.modules[0].declarations;
    let callee = declarations[1].typing_owner();
    let caller = declarations[2].typing_owner();
    let conjunct = program
        .body_tree
        .owner(callee)
        .root(super::Slot::Requires)
        .unwrap();
    let deferred = program.deferred_in(caller);
    let sites: Vec<_> = deferred
        .iter()
        .filter(|item| item.entry == Entry::Select && item.origin == (callee, Some(conjunct)))
        .map(|item| item.at)
        .collect();
    assert_eq!(sites.len(), 2);
    assert_ne!(sites[0], sites[1]);
    let cached = program.obligations((0, 2));
    for at in sites {
        program.defer_to_instances(caller, (callee, conjunct), Entry::Select, at);
        assert!(Arc::ptr_eq(&cached, &program.obligations((0, 2))));
    }
}

/// OPS-2, GEN-7: a part reported at a site is recorded once, however
/// many readings report it, so the record is bounded by the distinct
/// parts, sites and declarations.
#[test]
fn a_reported_part_is_recorded_once() {
    use crate::types::{Scalar, Type};

    let program = analyse_callback("module m\nconst a: i64 = 1\nconst b: bool = true\n");
    let declarations = &program.modules[0].declarations;
    let (first, second) = (
        declarations[0].typing_owner(),
        declarations[1].typing_owner(),
    );
    let at = declarations[0].at;
    let bool_type = Type::Scalar(Scalar::Bool);
    let before = program.reported_parts.borrow().len();
    for _ in 0..5 {
        program.record_reported_part((first, at, bool_type.clone()));
    }
    assert_eq!(program.reported_parts.borrow().len(), before + 1);
    program.record_reported_part((second, at, bool_type.clone()));
    program.record_reported_part((first, declarations[1].at, bool_type));
    program.record_reported_part((first, at, Type::Scalar(Scalar::I64)));
    assert_eq!(program.reported_parts.borrow().len(), before + 4);
}

/// OPS-2, GEN-7: a part reported by nested failed callback trials, a
/// callback whose body gives another its own, is one report of the
/// declaration and one recorded key, restored once with the failure
/// that reports it; the instance `inner<bool>` repeats neither.
#[test]
fn nested_failed_trials_restore_one_key_and_report_once() {
    let source = concat!(
        "module m\n",
        "struct Grade {\n    rank: i64\n}\n",
        "impl const fn eq_<T>(lhs: T, rhs: Grade) -> bool => true\n",
        "impl const fn eq_<T>(lhs: Grade, rhs: T) -> bool => false\n",
        "operator choose<X, Y>(f: const fn(X) -> bool, x: Y) -> i64\n",
        "impl const fn choose<V>(f: const fn(V) -> bool, x: V) -> i64 => 2\n",
        "const fn inner<T>(x: T, g: Grade) -> bool =>\n",
        "    choose(fn(a) => choose(fn(b) => (b, g) == (b, g), a) == 2, x) == 2\n",
        "export const fn j(x: bool, g: Grade) -> bool => inner(x, g)\n",
    );
    let mut sources = SourceMap::new();
    let mut files: Vec<ParsedFile> = crate::CORE_FILES
        .iter()
        .map(|(name, text)| parsed(&mut sources, name, text))
        .collect();
    files.push(parsed(&mut sources, "nested.hgl", source));
    let mut diagnostics = Diagnostics::new();
    let program = crate::analyse(&files, &mut diagnostics);
    let errors: Vec<_> = diagnostics
        .as_slice()
        .iter()
        .filter(|report| report.code == Code::Catalogued(codes::OPERATOR_NO_CANDIDATE))
        .collect();
    assert_eq!(errors.len(), 1, "{diagnostics:?}");
    assert_eq!(program.reported_parts.borrow().len(), 1);
}

/// TYPE-18: published locations are for reports. Changing them cannot
/// redirect a cold annotation lookup into a different declaration.
#[test]
fn annotation_lookup_ignores_equal_report_sites() {
    let mut program = analyse_callback("module m\nconst a: i64 = 1\nconst b: bool = true\n");
    let module = &mut program.modules[0];
    assert_eq!(module.written.len(), 2);
    module.written[1].at = module.written[0].at;
    for (&key, expected) in program.modules[0]
        .annotation_keys
        .iter()
        .zip(["i64", "bool"])
    {
        let body = program.body_tree.owner(key.owner());
        let used = body.use_at(body.term_site(key.term())).unwrap();
        let annotation = program.written_of(key.owner(), used).unwrap();
        assert_eq!(annotation.ty.to_string(), expected);
    }
}

/// ERR-9, TYPE-7: a missing number leaves the implicit sequence intact.
#[test]
fn a_missing_enum_number_does_not_hide_the_next_value() {
    let mut sources = SourceMap::new();
    let file = sources
        .add("m.hgl", "module m\nenum E { a, b = , c }\n")
        .unwrap();
    let mut diagnostics = Diagnostics::new();
    let program = analyse_files(&sources, &[file], &mut diagnostics);
    assert_eq!(diagnostics.len(), 1, "{diagnostics:?}");
    let crate::Detail::Enum(read) = &program.modules[0].details[0] else {
        panic!("the enum is still present");
    };
    let values: Vec<_> = read.members.iter().map(|member| member.value).collect();
    assert_eq!(values, [Some(0), Some(1), Some(2)]);
}

#[test]
fn comparison_in_a_runnable_example_keeps_the_comment_sites() {
    // SDOC-9, GEN-14: a multiline comparison trial must have the same
    // margin mapping as the lossless test. OPS-2 reports the second sign.
    let source = "module m\n/**\nExamples:\n    > ~~~hgl\n    > let a = 1\n    > let b = 2\n    > let c = 3\n    > assert (a<b\n    >     >(c))\n    > ~~~\n*/\nexport const fn helper() -> i64 => 1\n";
    let diagnostics = typed_diagnostics(source);
    let [report] = diagnostics.as_slice() else {
        panic!("{diagnostics:?}")
    };
    assert_eq!(report.code.as_str(), "operator.no_candidate");
    let gt = source.find(">(c)").unwrap() as u32;
    assert_eq!(report.primary.span, Span::new(gt, gt + 1));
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

#[test]
fn types_in_slots_inputs_and_quantifier_domains() {
    // GEN-10, TYPE-10: the pack domain is a type, the list size is
    // a value. The callable has its own reader (FN-17).
    let tree = store(concat!(
        "module m\n",
        "const fn f<T, ...Ts>(x: list<T, unbounded>, cb: const fn(T) -> T) -> T ",
        "requires each U in Ts { U == T } => cb(x[0])\n"
    ));
    let body = &tree.owners[0];
    let positions: Vec<_> = super::walk::written(body, super::walk::roots(body))
        .into_iter()
        .filter_map(|node| {
            let used = super::Use {
                term: node.term,
                at: node.site,
            };
            crate::read::type_position(body, used).then(|| super::walk::text(body, used))
        })
        .collect();
    assert_eq!(
        positions,
        ["list<T, unbounded>", "T", "T", "T", "T", "Ts", "U", "T"]
    );
}

/// GEN-14: a 24-way overlap must not allocate all 2^24 subtrees.
/// Count actual retained nodes rather than measuring elapsed time.
#[test]
fn angle_expansion_stays_within_the_expression_allowance() {
    let list = ["a<b,c>(d)"; 24].join(",");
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

/// GEN-14, FN-14, UNIT-10: inspect publication order before any
/// sorting by source position. An unresolved run leaves its neighbours.
#[test]
fn angle_reports_wait_for_the_guard_occurrence() {
    let source = "module m\nconst fn outer(b:i64,c:i64) -> bool {\nvar x = 1\nvar y = 2\nlet f = fn() => x + y<b>(c)\nreturn left + unknown<b>(c) * right\n}\n";
    let diagnostics = typed_diagnostics(source);
    let names: Vec<_> = diagnostics
        .as_slice()
        .iter()
        .filter(|d| matches!(d.code.as_str(), "name.captured" | "name.unknown"))
        .map(|d| {
            let span = d.primary.span;
            &source[span.start as usize..span.end as usize]
        })
        .collect();
    assert_eq!(names, ["x", "y", "left", "unknown", "right"]);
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
    let runs = ["a<b,c>(d)"; 20].join(",");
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

/// UNIT-12, FN-10, GEN-14: lookahead through the arrow records the
/// same parameter site the selected lambda uses to hide the callable.
#[test]
fn angle_guard_keeps_the_hidden_callable_site() {
    let text = "module m\n\
        const fn x() -> i64 => 1\n\
        const fn apply(f:const fn(i64) -> bool, rhs:bool) -> bool => f(1) && rhs\n\
        const fn call(b:i64,c:i64,d:i64) -> bool => apply(fn(x) => x<b,c>(d))\n";
    let (files, _) = built(text);
    let program = crate::analyse(&files, &mut Diagnostics::new());
    let module = program.module("m").unwrap();
    assert_eq!(module.hidden_callable_sites.len(), 1);
    let site = module.hidden_callable_sites.values().next().unwrap();
    assert_eq!(&*module.hidden_callables[site][0].0, "x");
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
