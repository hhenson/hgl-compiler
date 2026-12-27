//! The list of core's operations against the pinned core.

use super::{OPERATIONS, Operation, OperationId, Operations, natives, parameters, result};

/// An operation as a failed comparison shows it.
fn shown(row: &Operation) -> String {
    let result = row.result.unwrap_or("nothing");
    let parameters = row.parameters.join(", ");
    format!("{:?} {}({parameters}) -> {result}", row.form, row.name)
}

/// NATIVE-1: each native function of the pinned core has one row, in core's
/// order, and a row that core does not declare is marked `ahead`.
#[test]
fn the_list_is_every_native_function_of_the_pinned_core() {
    let program = crate::tests::program(&[("m.hgl", "module m\n")]);
    let core = &program.modules[program.core().unwrap()];
    let declared: Vec<_> = natives(&program)
        .map(|(_, declaration, form, signature)| {
            let name = &core.declarations[declaration].name;
            let parameters = parameters(signature).join(", ");
            let result = match result(signature) {
                none if none.is_empty() => "nothing".to_string(),
                some => some,
            };
            format!("{form:?} {name}({parameters}) -> {result}")
        })
        .collect();
    let (ahead, listed): (Vec<_>, Vec<_>) = OPERATIONS.iter().partition(|row| row.ahead);
    let listed: Vec<_> = listed.into_iter().map(shown).collect();
    let missing: Vec<_> = declared
        .iter()
        .filter(|key| !listed.contains(key))
        .collect();
    let stale: Vec<_> = listed
        .iter()
        .filter(|key| !declared.contains(key))
        .collect();
    assert!(
        missing.is_empty() && stale.is_empty(),
        "missing rows: {missing:#?}\nstale rows: {stale:#?}"
    );
    assert_eq!(listed, declared, "the rows are not in core's order");
    for row in ahead.into_iter().map(shown) {
        assert!(!declared.contains(&row), "core declares it now: {row}");
    }
}

/// Every declaration finds its own row, those of `map` that share their types
/// too. FN-15: one with a `var` parameter gives nothing, so
/// [`Operation::changes`] is true of it.
#[test]
fn every_native_function_is_its_own_operation() {
    let program = crate::tests::program(&[("m.hgl", "module m\n")]);
    let operations = Operations::of(&program);
    let mut found = Vec::new();
    for (module, declaration, _, signature) in natives(&program) {
        let id = operations.get(module, declaration).unwrap();
        found.push(id);
        if signature.parameters.iter().any(|parameter| parameter.var) {
            assert!(id.get().changes(), "{}", shown(id.get()));
        }
    }
    let listed: Vec<_> = OperationId::all().filter(|id| !id.get().ahead).collect();
    assert_eq!(found, listed);
    // A function of core with a body is none.
    let core = program.core().unwrap();
    let written = (0..program.modules[core].declarations.len())
        .filter(|&index| program.modules[core].bodies[index].is_some());
    for declaration in written {
        assert_eq!(operations.get(core, declaration), None);
    }
}
