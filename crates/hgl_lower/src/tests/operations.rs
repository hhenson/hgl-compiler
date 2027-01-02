//! The list of core's operations against the pinned core.

use super::{Declared, OPERATIONS, Operation, OperationId, Operations, form};
use hgl_analyser::{DeclarationKind, Program};

/// An operation as a failed comparison shows it.
fn shown(row: &Operation) -> String {
    let result = row.result.unwrap_or("nothing");
    let (generics, parameters) = (row.generics.join(", "), row.parameters.join(", "));
    let unnamed = row.unnamed.join(", ");
    format!(
        "{:?} {}<{generics}; {unnamed}>({parameters}) -> {result}",
        row.form, row.name
    )
}

/// The position of each native function that core declares, by its kind alone.
/// A native type and a native adaptor are none.
fn natives(program: &Program) -> Vec<usize> {
    let core = &program.modules[program.core().unwrap()];
    let native = |index: &usize| {
        matches!(
            core.declarations[*index].kind,
            DeclarationKind::NativeFunction(_)
                | DeclarationKind::NativeImplementation(_)
                | DeclarationKind::NativeCandidate(..)
                | DeclarationKind::NativeCandidateImplementation(_)
        )
    };
    (0..core.declarations.len()).filter(native).collect()
}

/// NATIVE-1: each native function of the pinned core has one row, in core's
/// order. One of a form the list has no name for is shown as that. A row that
/// core does not declare is marked `ahead`, and written once.
#[test]
fn the_list_is_every_native_function_of_the_pinned_core() {
    let program = crate::tests::program(&[("m.hgl", "module m\n")]);
    let core = program.core().unwrap();
    let declared: Vec<_> = natives(&program)
        .into_iter()
        .map(|index| match Declared::of(&program, core, index) {
            Some(native) => {
                let (generics, parameters) =
                    (native.generics.join(", "), native.parameters.join(", "));
                let unnamed = native.unnamed.join(", ");
                let result = native.result.as_deref().unwrap_or("nothing");
                format!(
                    "{:?} {}<{generics}; {unnamed}>({parameters}) -> {result}",
                    native.form, native.name
                )
            }
            None => {
                let declaration = &program.modules[core].declarations[index];
                format!("no form: {:?} {}", declaration.kind, declaration.name)
            }
        })
        .collect();
    let (ahead, listed): (Vec<_>, Vec<_>) = OPERATIONS.iter().partition(|row| row.ahead);
    let listed: Vec<_> = listed.into_iter().map(shown).collect();
    assert_eq!(listed, declared);
    let ahead: Vec<_> = ahead.into_iter().map(shown).collect();
    for (index, row) in ahead.iter().enumerate() {
        assert!(!declared.contains(row), "core declares it now: {row}");
        assert!(!ahead[..index].contains(row), "written twice: {row}");
    }
}

/// NATIVE-1, NATIVE-2: a temporal native that is no candidate, and an
/// implementation part, are no operation of the list.
#[test]
fn a_native_of_another_form_is_no_operation() {
    use hgl_analyser::Role::{Temporal, Value};
    for kind in [
        DeclarationKind::NativeFunction(Temporal),
        DeclarationKind::NativeImplementation(Value),
        DeclarationKind::NativeCandidateImplementation(Temporal),
        DeclarationKind::Function(Value),
    ] {
        assert_eq!(form(kind), None, "{kind:?}");
    }
}

/// Every declaration finds its own row, those of `map` that share their types
/// too.
#[test]
fn every_native_function_is_its_own_operation() {
    let program = crate::tests::program(&[("m.hgl", "module m\n")]);
    let operations = Operations::of(&program);
    let core = program.core().unwrap();
    let mut found = Vec::new();
    for index in natives(&program) {
        let id = operations.get(core, index).unwrap();
        found.push(id);
    }
    let listed: Vec<_> = OperationId::all().filter(|id| !id.get().ahead).collect();
    assert_eq!(found, listed);
    // A function of core with a body is none.
    let written = (0..program.modules[core].declarations.len())
        .filter(|&index| program.modules[core].bodies[index].is_some());
    for declaration in written {
        assert_eq!(operations.get(core, declaration), None);
    }
}

/// GEN-8: a function's type parameter is its position, not its spelling. A
/// type of the name that the row has is another type.
#[test]
fn a_function_is_matched_by_the_position_of_its_generics() {
    let matches = |name: &str, generics: &[&str], parameters: &[&str], result: Option<&str>| {
        let declared = Declared {
            name: name.to_string(),
            form: super::Form::Function,
            generics: generics.iter().map(ToString::to_string).collect(),
            unnamed: Vec::new(),
            parameters: parameters.iter().map(ToString::to_string).collect(),
            var_parameters: Vec::new(),
            result: result.map(str::to_string),
        };
        OPERATIONS.iter().any(|row| row.declares(&declared))
    };
    assert!(matches("append", &["V"], &["list<V>", "V"], None));
    assert!(matches("append", &["T"], &["list<T>", "T"], None));
    assert!(!matches("append", &["T"], &["list<V>", "T"], None));
    assert!(!matches("append", &["T"], &["list<T>", "T"], Some("T")));
    let keys = |generics: &[&str]| matches("_dict_keys", generics, &["dict<A, B>"], Some("set<A>"));
    assert!(keys(&["A", "B"]));
    assert!(!keys(&["B", "A"]));
}

/// GEN-8, NATIVE-7: alternate Core binder names still select the canonical
/// operation and therefore its provider. Changing positions changes the type.
#[test]
fn candidate_binders_are_positional() {
    use super::Form::{Candidate, Wired};
    type Example = (
        super::Form,
        &'static str,
        &'static [&'static str],
        Option<&'static str>,
        &'static [&'static str],
    );
    let examples: &[Example] = &[
        (
            Candidate,
            "put",
            &["GlobalState", "str", "Item"],
            None,
            &["Item"],
        ),
        (Candidate, "len", &["list<Item>"], Some("i64"), &["Item"]),
        (Candidate, "len", &["set<Item>"], Some("i64"), &["Item"]),
        (
            Candidate,
            "len",
            &["dict<Key, Val>"],
            Some("i64"),
            &["Key", "Val"],
        ),
        (
            Candidate,
            "has",
            &["dict<Key, Val>", "Key"],
            Some("bool"),
            &["Key", "Val"],
        ),
        (
            Candidate,
            "has",
            &["set<Item>", "Item"],
            Some("bool"),
            &["Item"],
        ),
        (
            Candidate,
            "remove",
            &["dict<Key, Val>", "Key"],
            None,
            &["Key", "Val"],
        ),
        (Candidate, "remove", &["set<Item>", "Item"], None, &["Item"]),
        (
            Candidate,
            "keys",
            &["dict<Key, Val>"],
            Some("set<Key>"),
            &["Key", "Val"],
        ),
        (
            Wired,
            "keys",
            &["dict<Key, Val>"],
            Some("set<Key>"),
            &["Key", "Val"],
        ),
        (
            Wired,
            "reduce",
            &["fn(A, A) -> A", "list<A>", "A?"],
            Some("A"),
            &["A"],
        ),
        (
            Wired,
            "reduce",
            &["fn(A, A) -> A", "set<A>", "A?"],
            Some("A"),
            &["A"],
        ),
        (
            Wired,
            "reduce",
            &["fn(A, A) -> A", "dict<B, A>", "A?"],
            Some("A"),
            &["B", "A"],
        ),
        (
            Wired,
            "reduce",
            &["fn(A, B) -> A", "list<B>", "A"],
            Some("A"),
            &["A", "B"],
        ),
        (Candidate, "eq_", &["Item", "Item"], Some("bool"), &["Item"]),
    ];
    for &(form, name, parameters, result, binders) in examples {
        // `reduce` also takes one or two facts of its function, each a `bool`.
        let facts = match (name, parameters) {
            ("reduce", [_, list, _]) if list.starts_with("list<") => 1,
            ("reduce", _) => 2,
            _ => 0,
        };
        let mut declared = Declared {
            name: name.into(),
            form,
            generics: binders.iter().map(ToString::to_string).collect(),
            unnamed: vec!["bool".into(); facts],
            parameters: parameters.iter().map(ToString::to_string).collect(),
            var_parameters: Vec::new(),
            result: result.map(str::to_owned),
        };
        assert_eq!(
            OPERATIONS
                .iter()
                .filter(|row| row.declares(&declared))
                .count(),
            1,
            "{declared:?}"
        );
        if binders.len() == 2 {
            declared.generics.reverse();
            assert!(
                !OPERATIONS.iter().any(|row| row.declares(&declared)),
                "{declared:?}"
            );
        }
    }
}

/// NATIVE-7: a provider takes the generic arguments of its row and no other.
/// A declaration with one more matches no row, whichever row it is.
#[test]
fn a_generic_parameter_that_the_row_lacks_is_another_operation() {
    let owned = |names: &[&str]| names.iter().map(ToString::to_string).collect::<Vec<_>>();
    for row in OPERATIONS {
        let mut declared = Declared {
            name: row.name.to_string(),
            form: row.form,
            generics: owned(row.generics),
            unnamed: owned(row.unnamed),
            parameters: owned(row.parameters),
            var_parameters: row.var_parameters.unwrap_or_default().to_vec(),
            result: row.result.map(str::to_string),
        };
        assert!(row.declares(&declared), "{row:?}");
        for extra in ["i64", "type"] {
            declared.unnamed.push(extra.to_string());
            let found = OPERATIONS.iter().find(|row| row.declares(&declared));
            assert_eq!(found, None, "{declared:?}");
            declared.unnamed.pop();
        }
    }
}

/// NATIVE-7: a call gives its generic arguments by position, so a parameter
/// that no type names is found wherever it stands.
#[test]
fn a_declaration_keeps_the_generic_parameters_that_no_type_names() {
    let text = "module core part more
native const fn probe_plain<T>(value: T) -> T
native const fn probe_last<T, const N: i64>(value: T) -> T
native const fn probe_first<const N: i64, T>(value: T) -> T
";
    let program = crate::tests::program(&[("more.hgl", text)]);
    let core = program.core().unwrap();
    let examples: [(&str, &[&str], &[&str]); 3] = [
        ("probe_plain", &["T"], &[]),
        ("probe_last", &["T"], &["i64"]),
        ("probe_first", &["T"], &["i64", "T"]),
    ];
    for (name, generics, unnamed) in examples {
        let declarations = &program.modules[core].declarations;
        let index = declarations.iter().position(|item| item.name == name);
        let declared = Declared::of(&program, core, index.unwrap()).unwrap();
        assert_eq!(declared.generics, generics, "{name}");
        assert_eq!(declared.unnamed, unnamed, "{name}");
    }
}
