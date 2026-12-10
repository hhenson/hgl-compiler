//! Goldens and checks of the body tree (#1437).
//!
//! Each fixture under `goldens/` is built alone and printed in the full
//! view; the text must equal its `.txt` golden. Set `HGL_BLESS=1` to
//! rewrite the goldens after a deliberate change, and review the diff.

use std::sync::Arc;

use hgl_diagnostics::{Diagnostics, Location};
use hgl_lexer::{lex, literal};
use hgl_parser::documentation::parse_examples;
use hgl_parser::{Entry, HasSpan, Limits, SyntaxKind, parse};
use hgl_source::{SourceMap, Span};

use super::dump::{View, store as dump_store};
use super::origin::WrittenForm;
use super::owner::OwnerRole;
use super::terms::{Head, Match, Operand, Primitive, ReadMode, Role, StaticChoice, Term};
use super::{BodyStore, Built, build, verify};
use crate::ParsedFile;

/// The fixtures, each `goldens/NAME.hgl` with its golden `goldens/NAME.txt`.
const GOLDENS: [(&str, &str); 8] = [
    ("worked_example", include_str!("goldens/worked_example.hgl")),
    ("declarations", include_str!("goldens/declarations.hgl")),
    ("expressions", include_str!("goldens/expressions.hgl")),
    ("statements", include_str!("goldens/statements.hgl")),
    ("types", include_str!("goldens/types.hgl")),
    ("application", include_str!("goldens/application.hgl")),
    ("recovery", include_str!("goldens/recovery.hgl")),
    ("documentation", include_str!("goldens/documentation.hgl")),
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
    let mut parsed = ParsedFile::new(file, root.clone());
    parsed.examples = parse_examples(sources, file, &root, Limits::default(), &mut diagnostics);
    parsed
}

/// Builds `text` alone, and verifies it.
fn built(text: &str) -> (Vec<ParsedFile>, Built) {
    let mut sources = SourceMap::new();
    let files = vec![parsed(&mut sources, "fixture.hgl", text)];
    let built = build(&files);
    verify(&built, &files);
    (files, built)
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
        let printed = dump_store(&built.store, View::Full);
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
    let printed = dump_store(&built.store, View::Compact);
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
    let body = &built.store.owners[0];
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
    assert_eq!(select[0].test, Match::Static(StaticChoice::Constructor));
    assert!(matches!(
        body.terms[select[0].body.term.index()],
        Term::Apply {
            head: Head::Callable(_),
            ..
        }
    ));
    assert_eq!(select[1].test, Match::Static(StaticChoice::Comparison));
    assert!(matches!(
        &body.terms[select[1].body.term.index()],
        Term::Gap { surviving } if surviving.is_empty()
    ));
    let unread = body.origin(select[1].body.at);
    assert_eq!(unread.form, WrittenForm::UnreadComparison);
    assert_eq!(unread.span, Span::new(start, start + 10));
    assert_eq!(unread.written_node_count, 0);
    let sites: Vec<&str> = unread.tokens.iter().map(|(_, site)| &*site.text).collect();
    assert_eq!(sites, ["a", "<", ",", ">", "(", ")"]);
}

#[test]
fn a_group_and_its_operand_are_one_term_at_two_origins() {
    // EXPR-1: `(x)` reuses its operand; the group's origin links to it.
    let (_, built) = built("module m\nconst fn f(x: i64) -> i64 => (x)\n");
    let body = &built.store.owners[0];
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
    let body = &built.store.owners[0];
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
        head: Head::Identity("add_"),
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
    let body = &built.store.owners[0];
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
    let node = built.bridge.node(site);
    assert_eq!(node.kind(), SyntaxKind::ExprStmt);
    assert_eq!(node.span(), call);
    // No node covers exactly `(x`.
    assert_eq!(body.sites.at(Location::new(file, Span::new(23, 25))), None);
}

#[test]
fn a_test_indexes_its_helpers_as_node_at_scans_them() {
    // TST-1: a helper is an owner of its own, written inside the test.
    let text = "module m\ntest t {\n    fn h() -> i64 => 1\n    assert h() == 1\n}\n";
    let (files, built) = built(text);
    let store = &built.store;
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
    let store = &built.store;
    let example = store.files[0].examples[0];
    let body = &store.owners[example.index()];
    assert_eq!(body.declaration.role, OwnerRole::Example);
    assert_eq!(body.key.parent, Some(store.files[0].items[0]));
    assert_eq!(body.key.ordinal, 1);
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
    let example_span = built.bridge.node(super::sites::Site {
        owner: example,
        origin: body.at,
    });
    assert_eq!(
        documented
            .sites
            .at(Location::new(files[0].file, example_span.span())),
        None
    );
}

#[test]
fn recovery_keeps_missing_children_and_readable_siblings() {
    let (_, built) = built(GOLDENS[6].1);
    let forms: Vec<WrittenForm> = built
        .store
        .owners
        .iter()
        .flat_map(|owner| owner.origins.iter().map(|origin| origin.form))
        .collect();
    assert!(forms.contains(&WrittenForm::Missing));
    assert!(forms.contains(&WrittenForm::Error));
    assert!(forms.contains(&WrittenForm::Recovered));
    let body = &built.store.owners[0];
    let missing = body
        .origins
        .iter()
        .find(|origin| origin.form == WrittenForm::Missing)
        .expect("a missing operand");
    assert!(missing.span.is_empty());
    assert_eq!(missing.written_node_count, 0);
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
    let (_, built) = built(GOLDENS[2].1);
    let store: Arc<BodyStore> = Arc::new(built.store);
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
            built.store.owners[0].terms.len()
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
            let body = &built.store.owners[key.owner().index()];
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
            let body = &built.store.owners[key.owner().index()];
            let site = body.term_site(key.term());
            matches!(body.terms[key.term().index()], Term::Select { .. })
                && Location::new(files[0].file, body.origin(site).span) == decision.at
                && **constructor == decision.constructor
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
        .store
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
    let key = super::TermKey::new(super::owner::OwnerId(owner as u32), tail.term);
    assert!(matches!(
        module.bindings.get(&key),
        Some(crate::Binding::Local { .. })
    ));
    assert!(decided.contains(&Some(true)), "{decided:?}");
    assert!(decided.contains(&Some(false)), "{decided:?}");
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
    let body = &built_types.store.owners[0];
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
        let body = &built.store.owners[0];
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
    let mut second = ParsedFile::new(
        sources.add("second.hgl", text).expect("a source file"),
        first.root.clone(),
    );
    second.examples = first.examples.clone();
    assert!(!first.examples.is_empty());
    let files = vec![first, second];
    let built = build(&files);
    let stats = verify(&built, &files);
    assert_eq!(stats.files, 2);
}

/// Debug builds check every `Typer::node_at` answer against the site
/// index of the owner the read is under (#1469). Each of an
/// application's store statements is read under its own owner, so the
/// second statement's written nodes are found, in its own index, where
/// a read under the first statement's owner finds none. A `type(...)`
/// query in an `instantiate` item is read under the item's owner.
// Release builds check nothing, so record nothing.
#[cfg(debug_assertions)]
#[test]
fn node_at_is_checked_under_the_owner_of_what_it_reads() {
    let module = concat!(
        "module demo\n",
        "export fn beats(const every: duration = 1s) -> i64 {\n",
        "    state count: i64 = 0\n",
        "    while {\n",
        "        count += 1\n",
        "        yield every: count\n",
        "    }\n",
        "}\n",
        "export const fn pick<T>() -> i64 => 3\n",
        "const fn tagged<const K: Type>() -> i64 => 3\n",
        "instantiate tagged<type(pick<i64>())>\n",
    );
    let application = concat!(
        "application demo.app\n",
        "use demo::{beats, pick}\n",
        "const base: i64 = 2\n",
        "inject global_state\n",
        "put(global_state, \"limit\", base + 1)\n",
        // A generic call: `node_at` reads its written arguments.
        "put(global_state, \"picked\", pick<i64>())\n",
        "eval beats()\n",
    );
    let mut sources = SourceMap::new();
    let mut files: Vec<ParsedFile> = crate::CORE_FILES
        .iter()
        .map(|(name, text)| parsed(&mut sources, name, text))
        .collect();
    files.push(parsed(&mut sources, "demo.hgl", module));
    files.push(parsed(&mut sources, "app.hgl", application));
    let mut diagnostics = Diagnostics::new();
    crate::values::NODE_AT_CHECKS.set(Some(Vec::new()));
    crate::analyse(&files, &mut diagnostics);
    let checks = crate::values::NODE_AT_CHECKS
        .take()
        .expect("the checks are recorded");
    assert!(!diagnostics.has_errors(), "{diagnostics:?}");
    // The store is built the same way every time: its owners are the
    // ones the analysis read under.
    let built = build(&files);
    let owners = |role: OwnerRole| {
        built
            .store
            .owners
            .iter()
            .enumerate()
            .filter(move |(_, body)| body.declaration.role == role)
            .map(|(index, body)| (super::OwnerId(index as u32), body))
    };
    let found_under = |owner: super::OwnerId, body: &super::OwnerBody| {
        let span = body.origin(body.at).span;
        checks.iter().any(|(checked, at, found)| {
            *checked == owner && *found && span.start <= at.span.start && at.span.end <= span.end
        })
    };
    let statements: Vec<_> = owners(OwnerRole::StoreItem).collect();
    assert_eq!(statements.len(), 3, "an inject and two puts");
    let (picked, body) = statements[2];
    assert!(found_under(picked, body), "the last store statement");
    let (item, body) = owners(OwnerRole::Instantiate)
        .next()
        .expect("an instantiate item");
    assert!(found_under(item, body), "the `type(...)` query's item");
}

/// The program keeps the body tree after analysis (#1469): a target's
/// layout queries and monomorphisation type bodies on the program
/// analysis returned, and debug builds check their `node_at` answers
/// against the site index too. A cold `type(...)` query, as a layout
/// query reads one, is such a read.
// Release builds check nothing, so record nothing.
#[cfg(debug_assertions)]
#[test]
fn node_at_is_checked_after_analysis() {
    let text = concat!(
        "module demo\n",
        "const fn pick<T>() -> i64 => 3\n",
        "const fn tagged<const K: Type>() -> i64 => 3\n",
        "instantiate tagged<type(pick<i64>())>\n",
    );
    let mut sources = SourceMap::new();
    let mut files: Vec<ParsedFile> = crate::CORE_FILES
        .iter()
        .map(|(name, text)| parsed(&mut sources, name, text))
        .collect();
    files.push(parsed(&mut sources, "demo.hgl", text));
    let mut diagnostics = Diagnostics::new();
    let program = crate::analyse(&files, &mut diagnostics);
    assert!(!diagnostics.has_errors(), "{diagnostics:?}");
    assert!(program.body_tree.is_some(), "the program keeps the tree");

    // After analysis: the query read cold, under its item's owner.
    let demo = files.last().expect("the module");
    let query = demo
        .root
        .descendants()
        .find(|node| node.kind() == SyntaxKind::TypeOfExpr)
        .expect("a `type(...)` query");
    crate::values::NODE_AT_CHECKS.set(Some(Vec::new()));
    let _ = crate::values::query_type(&program, demo.file, &query);
    let checks = crate::values::NODE_AT_CHECKS
        .take()
        .expect("the checks are recorded");
    let built = build(&files);
    let (item, _) = built
        .store
        .owners
        .iter()
        .enumerate()
        .find(|(_, body)| body.declaration.role == OwnerRole::Instantiate)
        .expect("an instantiate item");
    let item = super::OwnerId(item as u32);
    assert!(
        checks
            .iter()
            .any(|(owner, _, found)| *owner == item && *found),
        "no `node_at` checked after analysis: {checks:?}"
    );
}
