//! Checks of the whole analysis over the body tree (#1437), and the inputs of the
//! analyser's other unit tests.

mod nesting;
pub(crate) mod parts;
#[path = "../../../hgl_program/src/body/tests/inputs.rs"]
mod test_inputs;
use crate::obligations::ObligationReads;
use crate::obligations::Obligations;
pub(crate) use test_inputs::store;
use test_inputs::{built, parsed};

use std::sync::Arc;

use hgl_diagnostics::{Category, Code, Diagnostics, Location, Severity};
use hgl_parser::{Entry, HasSpan, Limits, parse_file};
use hgl_source::{SourceMap, Span};

use crate::body::origin::WrittenForm;
use crate::body::owner::OwnerRole;
use crate::body::terms::{CollectionMode, Head, Operand, Primitive, Role, Term};
use crate::body::{BodyStore, build};
use crate::values::calls::tests::{ANONYMOUS_READS, PHASE_PROBES, PHASE_ROOTS};
use crate::written::{WrittenSlice, WrittenView};
use crate::{ParsedFile, Program, analyse, codes};

/// A clause reference resolution binds: its name, its token's start
/// and its binding.
type Bound = (String, u32, crate::Binding);

fn test_inputs(
    sources: &SourceMap,
    files: &[hgl_source::FileId],
    diagnostics: &mut Diagnostics,
) -> Vec<ParsedFile> {
    files
        .iter()
        .map(|&file| {
            let tree = parse_file(
                sources,
                file,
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

/// The files of `text` alone, for a second verification.
fn parsed_alone(text: &str) -> Vec<ParsedFile> {
    let mut sources = SourceMap::new();
    vec![parsed(&mut sources, "fixture.hgl", text)]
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
    let files = test_inputs(sources, files, diagnostics);
    crate::analyse_with_selections(&files, &crate::Kept::new(), diagnostics)
}

/// SVC-17, SVC-48: checking more members of the same channel does not
/// repeat the walk that finds its call, even when the call comes last.
#[test]
fn channel_member_reads_share_the_search_for_calls() {
    let scans = [1, 64].map(|count| {
        let reads: String = (0..count)
            .map(|i| format!("    let s{i} = wire.status\n"))
            .collect();
        let body = format!(
            "feed heard() -> i64\nchannel wire(send: i64) -> i64\n\
             adaptor listener serves heard {{\n{reads}    heard = wire(1)\n}}\n"
        );
        let (diagnostics, walks) = analyse_with_core(
            &body,
            || crate::values::CHANNEL_SCANS.set(0),
            || crate::values::CHANNEL_SCANS.get(),
        );
        assert!(!diagnostics.has_errors(), "{diagnostics:?}");
        walks
    });
    assert!(scans[0] > 0);
    assert_eq!(scans[0], scans[1]);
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
    let kept = crate::Kept::new();
    let (_, checks) =
        crate::analyse_for_rejections(std::slice::from_ref(&file), &kept, &mut surviving);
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
        module
            .bindings
            .get(&crate::body::TermKey::new(owner, entry.term)),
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
            .get(&crate::body::TermKey::new(owner, domain.term)),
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
fn the_store_is_shared_across_threads() {
    let files = parsed_alone(include_str!(
        "../../../hgl_program/src/body/goldens/expressions.hgl"
    ));
    let program = crate::analyse(&files, &mut Diagnostics::new());
    let store: Arc<BodyStore> = program.body_tree;
    let shared = Arc::clone(&store);
    let owners = std::thread::spawn(move || shared.owners.len())
        .join()
        .expect("the thread reads the store");
    assert_eq!(owners, store.owners.len());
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
            let Term::Ref(crate::body::terms::NameKey::Lexical(path)) =
                &body.terms[key.term().index()]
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
                    crate::body::Use {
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
        .root(crate::body::owner::Slot::Body)
        .map(|root| body.term(root.term))
    else {
        panic!("an arrow body");
    };
    assert_eq!(body.origin(tail.at).form, WrittenForm::Paren);
    assert!(matches!(
        program.binding_of(crate::body::owner::OwnerId(owner as u32), *tail),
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
    let indexed = crate::read::index(&mut program, &mut diagnostics);
    let _ = crate::read::complete(&mut program, &indexed, &mut diagnostics);
    assert!(!diagnostics.has_errors(), "{diagnostics:?}");
    let reread = program.module("z").expect("the consumer");
    assert_eq!(reread.written, written);
    assert_eq!(reread.call_arguments, calls);
}

/// GEN-13, TYPE-7: the index numbers every enum and settles every kind
/// before the types of any declaration are read. `Outer` stands in the
/// module read first, and only `Inner` of the later one says what `N` is.
#[test]
fn every_declaration_is_indexed_before_one_is_complete() {
    use crate::types::{Detail, GenericKind};

    let mut sources = SourceMap::new();
    let files = [
        parsed(
            &mut sources,
            "a.hgl",
            concat!(
                "module a\n",
                "use b as lib\n",
                "export struct Outer<N> { inner: lib::Inner<N> }\n",
            ),
        ),
        parsed(
            &mut sources,
            "b.hgl",
            concat!(
                "module b\n",
                "export struct Inner<N> { items: list<f64, N> }\n",
                "export enum Side { buy, sell }\n",
            ),
        ),
    ];
    let mut diagnostics = Diagnostics::new();
    let mut program = crate::analyse(&files, &mut diagnostics);
    assert!(!diagnostics.has_errors(), "{diagnostics:?}");
    for module in &mut program.modules {
        module.details.clear();
        module.written.clear();
    }

    let indexed = crate::read::index(&mut program, &mut diagnostics);
    for module in &program.modules {
        assert!(module.written.is_empty(), "{:?}", module.written);
    }
    let details = |path: &str| &program.module(path).expect("a module").details[..];
    assert!(matches!(details("a"), [Detail::Plain]));
    let [Detail::Plain, Detail::Enum(side)] = details("b") else {
        panic!("only the enum has its detail: {:?}", details("b"));
    };
    let numbers: Vec<_> = side.members.iter().map(|member| member.value).collect();
    assert_eq!(numbers, [Some(0), Some(1)]);

    let _ = crate::read::complete(&mut program, &indexed, &mut diagnostics);
    assert!(!diagnostics.has_errors(), "{diagnostics:?}");
    let outer = program.module("a").expect("the first module");
    assert!(!outer.written.is_empty());
    let [Detail::Struct(read)] = &outer.details[..] else {
        panic!("a struct: {:?}", outer.details);
    };
    assert!(matches!(read.generics[0].kind, GenericKind::Value(_)));
}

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
    assert_eq!(crate::body::clean::faults(&built), Vec::new(), "{clause}");
    let names: Vec<String> = body
        .terms
        .iter()
        .enumerate()
        .filter(|(index, _)| body.origin(body.term_sites[*index]).form == WrittenForm::PackFor)
        .filter_map(|(_, term)| match term {
            Term::Ref(crate::body::terms::NameKey::Lexical(path)) => Some(path[0].text.to_string()),
            _ => None,
        })
        .collect();
    let pack = body
        .terms
        .iter()
        .find_map(|term| match term {
            Term::Apply {
                head: Head::Primitive(Primitive::Type(crate::body::terms::TypeConstructor::Pack)),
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
        .filter(|(key, _)| key.owner() == crate::body::owner::OwnerId(0))
        .filter(|(key, _)| body.origin(body.term_site(key.term())).form == WrittenForm::PackFor)
        .filter_map(|(key, binding)| match body.term(key.term()) {
            Term::Ref(crate::body::terms::NameKey::Lexical(path)) => Some((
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
    let mut second = first.clone();
    second.file = sources.add("second.hgl", text).expect("a source file");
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
        present: &[],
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

/// UNIT-13, TST-1 (#5575): a constant of a test that names one of the module
/// reads the module's own value. That one is worked out once, and never with
/// the candidates of the test.
#[test]
fn a_tests_constant_reads_the_modules_once() {
    use crate::constant::{Constants, EVALUATED, Scope, fails_to_evaluate};

    let text = concat!(
        "module demo\n",
        "operator pick<T>(x: T) -> i64\n",
        "impl const fn pick(x: i64?) -> i64 => 3\n",
        "const BASE: i64 = pick(1)\n",
        "const K: i64 = BASE\n",
        "test own {\n",
        "    impl const fn pick(x: i64) -> i64 => 1\n",
        "    const COPY: i64 = K\n",
        "    const AGAIN: i64 = COPY\n",
        "    assert true\n",
        "}\n",
    );
    let mut sources = SourceMap::new();
    let files = [parsed(&mut sources, "demo.hgl", text)];
    let program = analyse(&files, &mut Diagnostics::new());
    let index = program.module_index("demo").unwrap();
    let module = &program.modules[index];
    let constant = |name: &str| {
        let named = |declared: &crate::Declaration| declared.name == name;
        (index, module.declarations.iter().position(named).unwrap())
    };
    let (base, k, copy) = (constant("BASE"), constant("K"), constant("COPY"));
    let tests = crate::TestCandidateScope::of(&program, module, true);
    assert!(tests.is_some());
    // `signatures::constant_failures` reads ordinary and test declarations with
    // one reader, in the order they are written.
    for ordinary_first in [false, true] {
        let constants = Constants::default();
        let fails = |constants: &Constants, key| {
            let scope = Scope {
                program: &program,
                file: files[0].file,
                parameter: &|_| None,
                arguments: &[],
                type_packs: &[],
                present: &[],
                constants,
            };
            fails_to_evaluate(&scope, key)
        };
        EVALUATED.take();
        if ordinary_first {
            assert!(!fails(&constants, k));
        }
        constants.see(tests);
        assert!(!fails(&constants, constant("AGAIN")));
        let ordinary = constants.apart_in(None).unwrap();
        assert!(!fails(&ordinary, k));
        constants.see(None);
        assert!(!fails(&constants, k));
        let apart = constants.apart_in(tests).unwrap();
        assert!(!fails(&apart, constant("AGAIN")));
        let evaluated = EVALUATED.take();
        assert!(evaluated.contains(&(copy, tests)), "{evaluated:?}");
        let of_module: Vec<_> = (evaluated.iter().copied())
            .filter(|(key, _)| [base, k].contains(key))
            .collect();
        assert_eq!(of_module, [(base, None), (k, None)], "{ordinary_first}");
    }
}

/// #1653: the analysed program can outlive its parser inputs and move
/// to another thread. Check the four written views after dropping them.
#[test]
fn program_owns_its_written_views_without_parser_inputs() {
    fn assert_send<T: Send>() {}
    assert_send::<crate::Program>();
    for text in [
        include_str!("../../../hgl_program/src/body/goldens/declarations.hgl"),
        include_str!("../../../hgl_program/src/body/goldens/application.hgl"),
    ] {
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
    let owner = crate::body::OwnerId(0);
    let used = crate::body::Use {
        term: crate::body::TermId(0),
        at: crate::body::OriginId(0),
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

/// Reads one number of [`Work`].
type Count = fn(Work) -> usize;

/// What the analysis of a program did that could grow faster than it.
#[derive(Clone, Copy, Debug)]
struct Work {
    /// The selections made for comparisons of constants.
    selected: usize,
    /// The programs copied for them.
    copied: usize,
    /// The scopes built to read a constant in.
    scopes: usize,
    /// The expressions read from their source, again too.
    reads: usize,
}

/// The work for `modules` modules with `uses` of each comparison of constants.
/// Each module compares a type of its own and one that all of them share, also
/// in an instance, and has an equality that is no constant.
fn constant_work(modules: usize, uses: usize) -> Work {
    use crate::values::part_equalities::SELECTIONS;
    use crate::values::{READS, SCOPES};

    let ranked = |name: &str| {
        format!(
            "struct {name} {{ rank: i64 }}\n\
             impl const fn compare_(lhs: {name}, rhs: {name}) -> CmpResult => .less\n"
        )
    };
    let shared = format!(
        "module shared\n{}",
        ranked("Shared").replacen("struct", "export struct", 1)
    );
    let mut files = vec![("shared.hgl".to_string(), shared)];
    for module in 0..modules {
        let mut text = format!(
            "module m{module}\nuse shared as s\n{}\
             struct Plain {{ rank: i64 }}\n\
             const fn plain(a: Plain, b: Plain) -> bool => a == b\n\
             struct Flag<const B: bool> {{ value: i64 }}\n\
             native const fn flag<const B: bool>() -> Flag<B>\n\
             native const fn wide<const N: i64>() -> list<i64, N>\n\
             const fn chosen(x: Own) -> i64 => if x == x {{ 2 }} else {{ 1 }}\n\
             const fn sized<const X: Own>() -> bool {{\n    \
                 let xs = wide<chosen(X)>()\n    \
                 return true\n\
             }}\n",
            ranked("Own")
        );
        for used in 0..uses {
            text += &format!(
                "const fn own{used}() -> Flag<true> => flag<(Own(rank: 1) < Own(rank: 2))>()\n\
                 const fn same{used}() -> Flag<false> => flag<(Own(rank: 1) == Own(rank: 2))>()\n\
                 const fn both{used}() -> Flag<true> => \
                 flag<(s::Shared(rank: 1) < s::Shared(rank: 2))>()\n\
                 const fn size{used}() -> bool => sized<Own(rank: {used})>()\n"
            );
        }
        files.push((format!("m{module}.hgl"), text));
    }
    read_files_with_core(
        files,
        || {
            SELECTIONS.set([0; 2]);
            SCOPES.set(0);
            READS.set(0);
        },
        |_, diagnostics| {
            assert!(!diagnostics.has_errors(), "{diagnostics:?}");
            let [selected, copied] = SELECTIONS.get();
            Work {
                selected,
                copied,
                scopes: SCOPES.get(),
                reads: READS.get(),
            }
        },
    )
}

/// GEN-7l, OPS-12: a comparison of constants selects its candidate once for
/// its type, however many places compare it, and copies no program for it.
/// The second half of the modules, or of the uses in them, costs no more
/// scopes and reads than the first: what core costs alone is left out, as it
/// would hide a growth that is faster.
#[test]
fn selections_for_constants_grow_no_faster_than_the_program() {
    let grows_evenly = |name: &str, [none, once, twice]: [Work; 3]| {
        let counts: [(&str, Count); 3] = [
            ("selections", |work| work.selected),
            ("scopes", |work| work.scopes),
            ("reads", |work| work.reads),
        ];
        for (what, of) in counts {
            let [none, once, twice] = [none, once, twice].map(of);
            assert!(
                twice - once <= once - none,
                "{name}: {what} went from {none} to {once} and then to {twice}"
            );
        }
        assert_eq!([none, once, twice].map(|work| work.copied), [0; 3]);
    };
    let once = constant_work(3, 2);
    assert!(once.selected > 0, "the comparisons select nothing");
    assert!(once.scopes > 0 && once.reads > 0, "{once:?}");
    let modules = [constant_work(0, 2), once, constant_work(6, 2)];
    grows_evenly("modules", modules);
    let more = constant_work(3, 4);
    grows_evenly("uses", [constant_work(3, 0), once, more]);
    // More uses of the same types select nothing more.
    assert_eq!(more.selected, once.selected);
}

/// EXPR-5, EXPR-9, FN-8, FN-17 (#5298): what nests is not read again at each
/// level, and neither is a call that is rejected. Four more levels may cost a few
/// times what the four before them do, as the work at one level can grow with
/// its depth. Two readings at each level would cost 16 times as much.
#[test]
fn readings_do_not_multiply_with_nesting() {
    use crate::values::READS;

    let dependent = nesting::dependent_calls("i64");
    let mapped = "fn same(x: i64) -> i64 { when { return x } }\n\
         fn nested(d: dict<str, i64>, x: i64) -> dict<str, i64> => NESTED\n";
    let map = "map(same, HELD)";
    // GEN-5: each level is tried as both lists, but its result is an `i64` in
    // each, so its reading is kept (#1039).
    let closed = "operator wrap<T>(values: T) -> i64\n\
         impl const fn wrap(values: list<i64>) -> i64 => 0\n\
         impl const fn wrap(values: list<f64>) -> i64 => 0\n\
         const fn nested() -> i64 => NESTED\n";
    for (text, level, innermost, rejected) in [
        (dependent.as_str(), "pick(taken, 1, HELD)", "x", None),
        (nesting::LATE_VALUE, "{1: HELD}", "late", None),
        // EXPR-33: a key that is a connection makes each level a call.
        (nesting::LATE_VALUE, "{k: HELD}", "late", None),
        (mapped, map, "d", None),
        (closed, "wrap([HELD])", "1", None),
        // A name that is not defined, and a value that `map` cannot split (MAP-3).
        (mapped, map, "missing", Some(codes::NAME_UNKNOWN)),
        (mapped, map, "x", Some(codes::OPERATOR_NO_CANDIDATE)),
    ] {
        // The readings of Core are in each count.
        let [first, second, third] = [12, 16, 20].map(|depth| {
            let text = nesting::nested(text, (level, innermost), depth);
            let (diagnostics, reads) = analyse_with_core(&text, || READS.set(0), || READS.get());
            // No other error stands for the fault, a spent allowance least of all:
            // it would end the readings early.
            let mut errors: Vec<_> = (diagnostics.as_slice().iter())
                .filter(|report| report.severity == Severity::Error)
                .map(|report| report.code.as_str())
                .collect();
            errors.dedup();
            assert_eq!(errors, Vec::from_iter(rejected), "{text}{diagnostics:?}");
            reads
        });
        assert!(
            second > first && third - second <= 4 * (second - first),
            "{level} around {innermost}: {first}, {second} and {third} readings \
             at 12, 16 and 20 levels"
        );
    }
}

/// EXPR-5: where each level has to be read again, the readings of a statement
/// are counted and stop at its allowance. A value read before a generic
/// struct's arguments are found is read again once they are (GEN-2), and an
/// argument whose place decides its type is read for each candidate (GEN-5).
/// A statement whose readings stop is rejected: it is never left unjudged.
#[test]
fn readings_of_one_statement_are_bounded() {
    use crate::values::READS;

    // The allowance is some 10,000 readings again, each of at most the hundred
    // or so expressions of the statement. Without it, 24 levels that double
    // the work need more than 16 million readings: that ends, and fails here.
    const DEPTH: usize = 24;
    const BOUND: usize = 2_000_000;
    let counted = |text: &str| analyse_with_core(text, || READS.set(0), || READS.get());
    let (_, core) = counted("");
    // The entries of two types give the sequence no type at any level.
    let boxed = "struct Box<T> { value: T }\n\
         const fn deep() {\n    let nested = NESTED\n}\n";
    let picked = "operator pick<T>(values: list<T>) -> T\n\
         impl const fn pick(values: list<i64>) -> i64 => values[0]\n\
         impl const fn pick(values: list<f64>) -> f64 => values[0]\n\
         const fn deep() {\n    let nested = NESTED\n}\n";
    for (text, level, innermost) in [
        (boxed, "Box(value: [HELD])", "1, \"x\""),
        (picked, "pick([HELD])", "1"),
    ] {
        let text = nesting::nested(text, (level, innermost), DEPTH);
        let (diagnostics, reads) = counted(&text);
        // The statement is judged, not cut off by the parser.
        assert!(
            (diagnostics.as_slice().iter()).all(|report| report.category != Category::Parse),
            "{diagnostics:?}"
        );
        assert!(
            (diagnostics.as_slice().iter()).any(|report| {
                report.severity == Severity::Error && report.code.as_str() == codes::READING_LIMIT
            }),
            "{level}: the readings stopped with no report: {diagnostics:?}"
        );
        let reads = reads - core;
        assert!(
            (DEPTH..BOUND).contains(&reads),
            "{level}: {reads} readings at {DEPTH} levels"
        );
    }
}

/// OPS-12: a comparison that finds no candidate is not kept, so that a later
/// reading, which can find one, selects it.
#[test]
fn a_comparison_without_a_candidate_is_selected_again() {
    use crate::constant::Comparison;
    use crate::hir::BinaryOperator;
    use crate::values::part_equalities::compare_constants;
    use crate::{ConstantValue, Detail};

    let compared = |program: &Program| {
        let module = (program.modules.iter().find(|module| module.path == "m")).unwrap();
        let held = (module
            .declarations
            .iter()
            .position(|item| item.name == "held"))
        .unwrap();
        let Detail::Callable(signature) = &module.details[held] else {
            panic!("`held` is a function");
        };
        let ty = signature.parameters[0].ty.clone();
        let value = ConstantValue::Struct(
            Box::new(ty.clone()),
            vec![("rank".into(), ConstantValue::Int(1))],
        );
        compare_constants(
            program,
            &ty,
            None,
            BinaryOperator::Compare,
            [&value, &value],
            &Default::default(),
        )
    };
    let declared = "struct Own { rank: i64 }\nconst fn held(x: Own) -> Own => x\n";
    let early = read_with_core(declared, || (), |program, _| program.clone());
    // OPS-14: as a part it is ordered by its fields.
    assert!(matches!(compared(&early), Comparison::Ordered));
    // The type has the same place where the candidate is declared after it.
    let candidate = "impl const fn compare_(lhs: Own, rhs: Own) -> CmpResult => .less\n";
    let mut later = read_with_core(
        &format!("{declared}{candidate}"),
        || (),
        |program, _| program.clone(),
    );
    later.comparisons = early.comparisons.clone();
    for _ in 0..2 {
        let Comparison::Value(ConstantValue::Member(member)) = compared(&later) else {
            panic!("the candidate is not selected");
        };
        assert_eq!(member.name, "less");
    }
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
        warning.notes[0].contains("let members: set<i64> = {\n          1, 2\n      }"),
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
    assert!(warning.notes[0].contains("let members: set<i64> = {1,2}"));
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
    use hgl_parser::{Entry, HasSpan, Limits, parse_file};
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
        let tree = parse_file(
            &sources,
            file,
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
    fn direct_calls_avoid_module_scans() {
        // FN-7, EXPR-7: a graph's direct call keeps its body, as value
        // code's does, so its indices are read there and not looked up.
        let program = analyse_module(concat!(
            "module m\n",
            "fn plain<T>(src: T?) -> i64 => (fn(i: i64) => i)(0)\n",
            "fn indexed<T>(xs: list<i64>) -> i64 => (fn(i: i64) => xs[i])(0)\n",
        ));
        for name in ["plain", "indexed"] {
            hgl_program::lookup::LEXICAL_LOOKUPS.set(0);
            assert!(!dependent_index_for(&program, name));
            assert_eq!(hgl_program::lookup::LEXICAL_LOOKUPS.get(), 0, "{name}");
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
            "impl const fn build<T>() -> list<i64> requires T == list<i64> => [7]\n",
            "const fn make_opt<T>() -> T? => null\n",
            "const fn apply_one(f: const fn(i64) -> i64, x: i64) -> i64 => f(x)\n",
            "const fn close_over<T>(src: T?) -> i64 requires T in {list<i64>} => (fn(i: i64) => src[i])(0)\n",
            "const fn passed_arg<T>(src: T?) -> i64 requires T in {list<i64>} => (fn(p) => p[0])(src)\n",
            "const fn typed_param<T>(x: T) -> i64 requires T in {list<i64>} {\n",
            "    let f = fn(p: T?) => p[0]\n",
            "    return 0\n",
            "}\n",
            "const fn grouped_unused<T>(src: T?) -> i64 requires T in {list<i64>} {\n",
            "    let f = (fn(i: i64) => src[i])\n",
            "    return 0\n",
            "}\n",
            "const fn grouped_statement<T>(src: T?) -> i64 requires T in {list<i64>} {\n",
            "    (fn(i: i64) => src[i])\n",
            "    return 0\n",
            "}\n",
            "const fn unused_captured<T>(src: T?) -> i64 requires T in {list<i64>} {\n",
            "    let f = fn(i: i64) => src[i]\n",
            "    return 0\n",
            "}\n",
            "const fn retained_dependent<T>(src: T?) -> i64 requires T in {list<i64>} => apply_one(fn(i: i64) => src[i], 0)\n",
            "fn graph_close<T>(src: T?) -> i64 requires T in {list<i64>} => (fn(i: i64) => src[i])(0)\n",
            "fn graph_passed<T>(src: T?) -> i64 requires T in {list<i64>} => (fn(p) => p[0])(src)\n",
            "fn graph_nested<T>(src: T?) -> i64 requires T in {list<i64>} => (fn(i: i64) => (fn(j: i64) => src[i + j])(0))(0)\n",
            "fn call_produced_operator<T>(i: i64) -> i64 requires T == list<i64> => (fn() -> i64 => build<T>()[i])()\n",
            "const fn call_produced_nullable<T>() -> i64 requires T in {list<i64>} => (fn() -> i64 => make_opt<T>()[0])()\n",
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
                let tree = parse_file(
                    &sources,
                    file,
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
    let tree = parse_file(
        &sources,
        file,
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
    read_with_core(body, reset, move |_, diagnostics| (diagnostics, measure()))
}

/// [`analyse_with_core`] whose `read` is given the program as well.
pub(crate) fn read_with_core<R: Send + 'static>(
    body: &str,
    reset: fn(),
    read: impl FnOnce(&Program, Diagnostics) -> R + Send + 'static,
) -> R {
    let source = format!("module m\n{body}");
    read_files_with_core(vec![("m.hgl".into(), source)], reset, read)
}

/// [`read_with_core`] of whole files, each given by its name and its text.
fn read_files_with_core<R: Send + 'static>(
    files: Vec<(String, String)>,
    reset: fn(),
    read: impl FnOnce(&Program, Diagnostics) -> R + Send + 'static,
) -> R {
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
            let given = files.iter().map(|(name, text)| (&**name, &**text));
            for (name, text) in crate::CORE_FILES.into_iter().chain(given) {
                let file = sources.add(name, text).unwrap();
                let tree = parse_file(&sources, file, Entry::SourceFile, limits, &mut diagnostics);
                trees.push((file, tree));
            }
            let parsed: Vec<_> = trees
                .iter()
                .map(|(file, tree)| {
                    let mut parsed = ParsedFile::new(*file, tree);
                    parsed.compiler_supplied = sources.file(*file).name().starts_with("<core>/");
                    parsed
                })
                .collect();
            reset();
            let program = analyse(&parsed, &mut diagnostics);
            read(&program, diagnostics)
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
    let tree = parse_file(
        &sources,
        file,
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
    let used = store.owner(first).root(crate::body::Slot::Body).unwrap();
    let other = store.owner(second).root(crate::body::Slot::Body).unwrap();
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
        .root(crate::body::Slot::Requires)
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
    let positions: Vec<_> = crate::body::walk::written(body, crate::body::walk::roots(body))
        .into_iter()
        .filter_map(|node| {
            let used = crate::body::Use {
                term: node.term,
                at: node.site,
            };
            crate::read::type_position(body, used).then(|| crate::body::walk::text(body, used))
        })
        .collect();
    assert_eq!(
        positions,
        ["list<T, unbounded>", "T", "T", "T", "T", "Ts", "U", "T"]
    );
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

/// GEN-6h.2, GEN-8d (#5940): learning two defaults costs one admission, not
/// a second admission for the all-empty list of type arguments.
#[test]
fn a_defaulted_tie_witness_is_admitted_once() {
    use crate::values::take_admissions;

    let source = concat!(
        "module m\n",
        "operator pick<U, T>(x: T) -> i64 requires T in {i64, list<U>}\n",
        "impl const fn pick(x: list<bool> = [true]) -> i64 => 1\n",
        "impl const fn pick(x: list<bool> = [false]) -> i64 => 2\n",
    );
    let mut sources = SourceMap::new();
    let input = parsed(&mut sources, "m.hgl", source);
    let mut diagnostics = Diagnostics::new();
    take_admissions();
    analyse(&[input], &mut diagnostics);
    let admissions = take_admissions();
    assert!(!diagnostics.has_errors(), "{diagnostics:?}");
    let warnings = diagnostics
        .as_slice()
        .iter()
        .filter(|report| report.severity == Severity::Warning)
        .count();
    assert_eq!(warnings, 2, "{diagnostics:?}");
    assert_eq!(admissions, 1, "{diagnostics:?}");
}
