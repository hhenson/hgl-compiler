//! Which locals of a node are its inputs, its `ref` inputs and its `out`,
//! read from the kind the analyser records and the parameter's position
//! (FN-3, FN-16, TIME-8).

use hgl_analyser::{Injectable, LocalKind};
use hgl_diagnostics::Diagnostics;

use crate::code::{Change, StatementKind, Value, ValueKind};
use crate::nodes::{Timer, Work, is_input, is_out, is_reference};

use super::{LIMITS, PASSES, body, declaration, program, signature};

/// FN-3: "a temporal parameter" is an input and a `const` one is not;
/// FN-16: a `ref` input is a reference. A parameter is the local at its
/// position, whatever the locals are called; a local of the kind
/// `Parameter` past the signature's parameters, as a removed function or
/// pack parameter leaves behind, is none. TIME-8: `out` and the timers
/// are read from the injected kind.
#[test]
fn a_local_is_an_input_by_its_position_and_out_by_its_kind() {
    let program = program(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "fn node(plain: i64, const fixed: i64, ref held: i64) -> i64 {\n",
            "    inject out, scheduler\n",
            "    when { return plain + fixed }\n",
            "}\n",
        ),
    )]);
    let body = body(&program, "m", "node");
    let signature = signature(&program, "m", "node");
    let parameters = signature.parameters.len();
    let signature = Some(signature);
    let named = |name: &str| {
        body.locals
            .iter()
            .position(|local| local.name == name)
            .unwrap_or_else(|| panic!("fixture local {name}"))
    };
    let (plain, fixed, held) = (named("plain"), named("fixed"), named("held"));
    assert_eq!(
        [
            is_input(&body.locals, signature, plain),
            is_input(&body.locals, signature, fixed),
            is_input(&body.locals, signature, held),
        ],
        [true, false, true]
    );
    assert_eq!(
        [
            is_reference(&body.locals, signature, plain),
            is_reference(&body.locals, signature, fixed),
            is_reference(&body.locals, signature, held),
        ],
        [false, false, true]
    );
    // A signature absent, as a test's or a module's store has none.
    assert!(!is_input(&body.locals, None, plain));
    assert!(!is_reference(&body.locals, None, held));
    // A parameter past the signature's, left by one removed.
    let mut locals = body.locals.clone();
    let mut extra = locals[plain].clone();
    extra.name = "removed".to_string();
    locals.push(extra);
    let removed = locals.len() - 1;
    assert_eq!(locals[removed].kind, LocalKind::Parameter);
    assert!(removed >= parameters);
    assert!(!is_input(&locals, signature, removed));
    assert!(!is_reference(&locals, signature, removed));
    // `out` and the timer, by kind and not by name.
    let out = named("out");
    assert!(is_out(&body.locals, out));
    assert!(!is_out(&body.locals, plain));
    let scheduler = named("scheduler");
    assert!(body.locals[scheduler].kind.injected().and_then(Timer::of) == Some(Timer::Scheduler));
    assert_eq!(body.locals[out].kind, LocalKind::Inject(Injectable::Out));
    // A name does not make a local `out`.
    let mut renamed = body.locals.clone();
    renamed[plain].name = "out".to_string();
    assert!(!is_out(&renamed, plain));
}

/// EXPR-7, TYPE-11: an element of a window's held list, and of an ordinary one,
/// has its list and its index beside the typed read. EXPR-2: a key written
/// first is evaluated first, one that is not constant in a block around the
/// read. TIME-1: a child of a temporal list has no plan.
#[test]
fn an_element_of_a_held_list_has_a_plan() {
    let program = program(&[(
        "m.hgl",
        "module m
fn window(w: rolling_window<i64, 2>, i: i64) -> i64 { when { return w[i] } }
fn keyed(w: rolling_window<i64, 2>, i: i64) -> i64 {
    when { return getitem_(key: i, container: w) }
}
fn first(w: rolling_window<i64, 2>) -> i64 {
    when { return getitem_(key: 0, container: w) }
}
fn child(xs: list<i64, 2>) -> i64 { when all_valid(xs) { return xs[0] } }
",
    )]);
    let lowered = crate::lower(&program, LIMITS, PASSES, &mut Diagnostics::new());
    let module = program.module_index("m").unwrap();
    let returned = |name: &str| -> &Value {
        let id = (module, declaration(&program.modules[module], name));
        let Work::Handlers(handlers) = &lowered.nodes.declared(id, None)[0].work;
        match &handlers[0].body.code.statements[0].kind {
            StatementKind::Publish {
                change: Change::Whole(value),
                ..
            } => value,
            other => panic!("{other:?}"),
        }
    };
    let element = |value: &Value| {
        assert!(matches!(value.kind, ValueKind::Typed(_)), "{value:?}");
        let element = value.element.as_ref().unwrap();
        assert_eq!(element.list.local(), Some(0));
        (element.index.local(), element.index_first)
    };
    assert_eq!(element(returned("window")), (Some(1), false));
    assert_eq!(element(returned("first")), (None, true));
    let ValueKind::Do(block, Some(read), _) = &returned("keyed").kind else {
        panic!("a block that binds the key");
    };
    let StatementKind::Let { local, value, .. } = &block.statements[0].kind else {
        panic!("the key bound first");
    };
    assert_eq!(value.local(), Some(1));
    assert_eq!(element(read).0, Some(*local));
    assert!(returned("child").element.is_none());
}
