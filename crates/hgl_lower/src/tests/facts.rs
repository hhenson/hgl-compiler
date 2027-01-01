//! The facts of a program's declarations, read as a writer does: with
//! `facts` and `vocabulary` alone, and no name of the analyser.

use hgl_diagnostics::Diagnostics;

use crate::facts::{DeclarationId, Facts};
use crate::vocabulary::{
    Argument, ConstantValue, DeclarationKind, GenericKind, NamedKind, Role, Scalar, Type,
};

use super::{LIMITS, PASSES, program};

const SOURCE: &str = r#"module m
export const most: i64 = 3
export enum Side { Buy, Sell = 5 }
export abstract struct Base<T> { value: T }
export struct Row : Base<i64?> { enabled: bool }
struct Box<T, const N: i64> { values: list<T, N> }
export const fn twice(x: i64) -> i64 => x * 2
fn read(boxed: Box<str, 2>, const by: i64 = 1) -> i64 => by
fn front<T>(items: list<T, 2>) -> T => items[0]
"#;

/// The module with this path.
fn module(facts: Facts<'_>, path: &str) -> usize {
    (0..facts.modules())
        .find(|module| facts.path(*module) == path)
        .expect("fixture module")
}

/// The declaration of `module` with this name.
fn named(facts: Facts<'_>, module: usize, name: &str) -> DeclarationId {
    facts
        .declarations(module)
        .find(|id| facts.name(*id) == name)
        .expect("fixture declaration")
}

/// Runs `check` on the facts of [`SOURCE`] and the position of its module.
fn with_facts(check: impl FnOnce(Facts<'_>, usize)) {
    let program = program(&[("m.hgl", SOURCE)]);
    let lowered = crate::lower(&program, LIMITS, PASSES, &mut Diagnostics::new());
    let facts = lowered.facts();
    check(facts, module(facts, "m"));
}

/// UNIT-1, UNIT-3, UNIT-11: modules, and the name, kind and visibility of
/// each declaration.
#[test]
fn declarations_have_their_names_and_kinds() {
    with_facts(|facts, m| {
        let core = facts.core().expect("the fixture has core");
        assert_ne!(core, m);
        assert!(!facts.is_application(m));
        let declared: Vec<_> = facts
            .declarations(m)
            .map(|id| (facts.name(id), facts.kind(id), facts.is_exported(id)))
            .collect();
        assert_eq!(
            declared,
            [
                ("most", DeclarationKind::Constant, true),
                ("Side", DeclarationKind::Enum, true),
                ("Base", DeclarationKind::Struct, true),
                ("Row", DeclarationKind::Struct, true),
                ("Box", DeclarationKind::Struct, false),
                ("twice", DeclarationKind::Function(Role::Value), true),
                ("read", DeclarationKind::Function(Role::Temporal), false),
                ("front", DeclarationKind::Function(Role::Temporal), false),
            ]
        );
        assert!(facts.declarations(m).all(|id| !facts.is_test_only(id)));
        let at = facts.at(named(facts, m, "most")).span;
        assert_eq!(&SOURCE[at.start as usize..at.end as usize], "most");
    });
}

/// FN-1, GEN-1, GEN-13: a callable's parameters, result and generics.
#[test]
fn a_callable_has_its_signature() {
    with_facts(|facts, m| {
        let read = facts.signature(named(facts, m, "read")).unwrap();
        let parameters: Vec<_> = read
            .parameters
            .iter()
            .map(|parameter| {
                let name = parameter.name.as_str();
                (name, parameter.constant, parameter.has_default)
            })
            .collect();
        assert_eq!(parameters, [("boxed", false, false), ("by", true, true)]);
        assert_eq!(read.result, Some(Type::Scalar(Scalar::I64)));
        assert!(facts.generics(named(facts, m, "read")).is_empty());

        let front = facts.generics(named(facts, m, "front"));
        assert_eq!(front.len(), 1);
        assert_eq!(
            (front[0].name.as_str(), &front[0].kind),
            ("T", &GenericKind::Type)
        );
    });
}

/// TYPE-4: a struct has its parents' fields first, in its own generic
/// parameters as declared and with the arguments of an application given.
#[test]
fn a_struct_has_its_fields() {
    with_facts(|facts, m| {
        let row = facts.members(named(facts, m, "Row")).unwrap();
        let names: Vec<_> = row.iter().map(|member| member.name.as_str()).collect();
        assert_eq!(names, ["value", "enabled"]);

        let id = named(facts, m, "Box");
        let generics: Vec<_> = facts.generics(id).iter().map(|g| g.name.as_str()).collect();
        assert_eq!(generics, ["T", "N"]);
        let [values] = facts.members(id).unwrap() else {
            panic!("one field");
        };
        assert!(matches!(&values.ty, Type::List { element, .. }
            if matches!(&**element, Type::Parameter { name, .. } if name == "T")));

        let read = facts.signature(named(facts, m, "read")).unwrap();
        let applied = &read.parameters[0].ty;
        assert!(matches!(applied, Type::Named {
            module, declaration, kind: NamedKind::Struct, arguments, ..
        } if (*module, *declaration) == id
            && matches!(arguments.as_slice(), [Argument::Type(_), Argument::Constant(_)])));
        let fields = facts.fields(applied).unwrap();
        let [(member, Type::List { element, size })] = fields.as_slice() else {
            panic!("one list field: {fields:?}");
        };
        assert_eq!(member.name, "values");
        assert_eq!(**element, Type::Scalar(Scalar::Str));
        let size = &size.as_ref().unwrap().value;
        assert!(matches!(size, ConstantValue::Int(2)), "{size:?}");
        assert!(facts.fields(&Type::Scalar(Scalar::I64)).is_none());
    });
}

/// TYPE-7, UNIT-13, NATIVE-6: the members of an enum, the type of a constant
/// and the properties of a native type of core's.
#[test]
fn other_declarations_have_what_they_are_made_of() {
    with_facts(|facts, m| {
        let side = facts.enum_members(named(facts, m, "Side")).unwrap();
        let members: Vec<_> = side
            .iter()
            .map(|member| (member.name.as_str(), member.value))
            .collect();
        assert_eq!(members, [("Buy", Some(0)), ("Sell", Some(5))]);
        let most = facts.constant_type(named(facts, m, "most"));
        assert_eq!(most, Some(&Type::Scalar(Scalar::I64)));

        let core = facts.core().unwrap();
        let clock = named(facts, core, "Clock");
        assert_eq!(facts.kind(clock), DeclarationKind::NativeType);
        assert!(facts.properties(clock).is_some());
    });
}

/// A question about another sort of declaration has no answer.
#[test]
fn a_declaration_answers_only_for_its_sort() {
    with_facts(|facts, m| {
        for id in facts.declarations(m) {
            let answers = [
                facts.signature(id).is_some(),
                facts.members(id).is_some(),
                facts.enum_members(id).is_some(),
                facts.properties(id).is_some(),
                facts.constant_type(id).is_some(),
            ];
            let given = answers.iter().filter(|given| **given).count();
            assert_eq!(given, 1, "{}", facts.name(id));
        }
    });
}

/// UNIT-14: the facts of each application are of its own program, and live
/// as long as that program, past the borrow of the lowered one.
#[test]
fn each_application_has_facts_of_its_own() {
    let lib = "module lib\nexport operator o(x: i64) -> i64\nexport const base: i64 = o(3)\n";
    let app = |name: &str, by: i64| {
        format!(
            "application {name}\nuse lib::{{o, base}}\nimpl const fn o(x: i64) -> i64 => x * {by}\nfn g() -> i64 => base\neval g()\n"
        )
    };
    let (p, q) = (app("p", 1), app("q", 7));
    let program = program(&[("lib.hgl", lib), ("p.hgl", &p), ("q.hgl", &q)]);
    let (first, second) = {
        let lowered = crate::lower(&program, LIMITS, PASSES, &mut Diagnostics::new());
        (lowered.facts(), lowered.other_applications[0].facts())
    };
    for (facts, own, other) in [(first, "p", "q"), (second, "q", "p")] {
        assert!(facts.is_application(module(facts, own)));
        assert!((0..facts.modules()).all(|module| facts.path(module) != other));
    }
}
