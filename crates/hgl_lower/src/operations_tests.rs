//! The list of core's operations against the pinned core.

use super::{Declared, OPERATIONS, Operation, OperationId, Operations, form};
use hgl_analyser::{DeclarationKind, Detail, Program};

/// An operation as a failed comparison shows it.
fn shown(row: &Operation) -> String {
    let result = row.result.unwrap_or("nothing");
    let (generics, parameters) = (row.generics.join(", "), row.parameters.join(", "));
    format!(
        "{:?} {}<{generics}>({parameters}) -> {result}",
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
                let result = native.result.as_deref().unwrap_or("nothing");
                format!(
                    "{:?} {}<{generics}>({parameters}) -> {result}",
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
/// too. FN-15: one with a `var` parameter gives nothing, so
/// [`Operation::changes`] is true of it. MAP-10: so it is of a wired one,
/// whose children can write to a stream.
#[test]
fn every_native_function_is_its_own_operation() {
    let program = crate::tests::program(&[("m.hgl", "module m\n")]);
    let operations = Operations::of(&program);
    let core = program.core().unwrap();
    let mut found = Vec::new();
    for index in natives(&program) {
        let id = operations.get(core, index).unwrap();
        found.push(id);
        let Detail::Callable(signature) = &program.modules[core].details[index] else {
            panic!("{} has no signature", shown(id.get()));
        };
        if signature.parameters.iter().any(|parameter| parameter.var)
            || id.get().form == super::Form::Wired
        {
            assert!(id.get().changes(), "{}", shown(id.get()));
        }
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

/// COLL-1, ERR-5: the length of a text and of a `bytes` can be past an `i64`,
/// so neither row is total.
#[test]
fn a_length_of_text_or_bytes_can_fail() {
    for of in ["str", "bytes"] {
        let mut rows = OPERATIONS.iter().filter(|row| row.name == "len");
        assert!(rows.find(|row| row.parameters == [of]).unwrap().fails);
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
            parameters: parameters.iter().map(ToString::to_string).collect(),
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
