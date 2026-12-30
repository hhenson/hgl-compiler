//! A selection's children and a loop's passes, lowered whole (#1657): what
//! each statement is, and where the key, the sources and the children of a
//! fixed list are taken (CTRL-3, CTRL-4, CTRL-7, CTRL-15).

use crate::each::{Each, Over};
use crate::selection::{Branch, Output, Selection, Step};
use crate::statement::Statement;
use crate::wire::{Operand, Parts, Temp, Wire, Wired};

use super::{At, program};

const SOURCE: &str = r#"module m
fn seen(x: f64) {}
fn deep(x: f64) -> f64 => x * 2.0
fn over(x: f64, y: f64) -> bool => x > y
fn keyed(p: f64, q: f64, b: bool) {
    if over(deep(p), if b { p } else { q }) { seen(p) }
}
fn several(p: f64, q: f64, b: bool) {
    var z = p
    let v = if b {
        z = q
        deep(p)
    }
    seen(v)
    seen(z)
}
fn nested(p: f64, xs: list<f64, 2>, b: bool, const n: i64) {
    if b {
        for x in xs {
            if x > p { seen(x) }
        }
        let m = n + 1
        if m > 2 { seen(p) }
    }
}
fn summed(vs: ...f64) -> f64 {
    var a = vs[0]
    for v in vs { a = a + v }
    return a
}
fn loop_return(p: f64, b: bool, const ns: list<i64>) -> f64 {
    for n in ns { if b { return p } }
    return p
}
"#;

fn last(statement: &Statement) -> &Step {
    statement.steps.last().expect("a step")
}

fn selected(statement: &Statement) -> &Selection {
    match last(statement) {
        Step::Selection(selection) => selection,
        step => panic!("a selection, not {step:?}"),
    }
}

fn each(statement: &Statement) -> &Each {
    match last(statement) {
        Step::Each(each) => each,
        step => panic!("a loop, not {step:?}"),
    }
}

/// CTRL-2, EXPR-2: the key is an operand, whose producers, a selection
/// among them, precede the selection in its statement.
#[test]
fn a_key_is_taken_from_its_producers() {
    let program = program(&[("m.hgl", SOURCE)]);
    let lowered = At::new(&program, "keyed", 0).lower(0);
    let [
        Step::Wire(_),
        Step::Selection(inner),
        Step::Wire(Wire {
            what: Wired::Call { .. },
            ..
        }),
        Step::Selection(outer),
    ] = lowered.steps.as_slice()
    else {
        panic!("the key's three producers, and the selection")
    };
    assert!(matches!(inner.key, Operand::Local { .. }));
    assert!(matches!(outer.key, Operand::Temp { name: Temp(2) }));
}

/// CTRL-3, CTRL-4, CTRL-14: what a branch gives is taken in its last
/// statement: the value from its producer, the `var` as the branch leaves
/// it, and, where the source writes no value, a connection that never ticks.
#[test]
fn a_branch_gives_from_its_last_statement() {
    let program = program(&[("m.hgl", SOURCE)]);
    let at = At::new(&program, "several", 1);
    let lowered = at.lower(1);
    let Step::Selection(selection) = &lowered.steps[0] else {
        panic!("a selection")
    };
    let z = at.local("z");
    assert!(matches!(
        selection.gives.as_slice(),
        [Output::Value { .. }, Output::Var(local)] if *local == z
    ));
    let [then, other] = selection.branches.as_slice() else {
        panic!("two branches")
    };
    let given = |branch: &Branch, statements: usize, silent: bool| {
        let (last, before) = branch.body.body.split_last().expect("a last statement");
        assert_eq!(before.len(), statements);
        assert_eq!(last.steps.len(), 1);
        let [value, var] = branch.sources.as_slice() else {
            panic!("two sources")
        };
        assert!(matches!(value, Operand::Temp { name: Temp(0) }));
        assert!(matches!(var, Operand::Local { local } if *local == z));
        assert_eq!(last.silent(value), silent);
        assert!(!last.silent(var));
    };
    given(then, 1, false);
    given(other, 0, true);
}

/// CTRL-7, CTRL-15: a loop in a child and a selection in its pass are
/// lowered with it, each with what is bound where it stands.
#[test]
fn a_child_is_lowered_whole() {
    let program = program(&[("m.hgl", SOURCE)]);
    let at = At::new(&program, "nested", 0);
    let lowered = at.lower(0);
    let [looped, declared, tested] = selected(&lowered).branches[0].body.body.as_slice() else {
        panic!("three statements")
    };
    let each = each(looped);
    assert!(matches!(
        each.over,
        Over::Positions {
            list: Ok(Operand::Local { local }),
            count: 2
        } if local == at.local("xs")
    ));
    let inner = selected(&each.pass[0]);
    assert_eq!(inner.captures.inputs, at.locals(&["x"]));
    assert!(matches!(last(declared), Step::Evaluate(_)));
    assert!(matches!(last(tested), Step::Choice(_)));
}

/// FN-19, CTRL-15: a loop over a fitted pack takes the parts of a list made
/// in its own statement.
#[test]
fn a_loop_over_a_pack_takes_its_parts() {
    let source = format!("{SOURCE}fn pair(p: f64, q: f64) -> f64 => summed(p, deep(q))\n");
    let program = program(&[("m.hgl", &source)]);
    let instances = crate::tests::typed(
        &program,
        crate::instances::CallableLimits {
            size: 128,
            total: usize::MAX,
            depth: 16,
            growth: 16,
        },
    );
    let instance = (0..)
        .map_while(|index| instances.at(index))
        .find(|instance| {
            let (module, declaration) = instance.key().declaration;
            program.modules[module].declarations[declaration].name == "summed"
        })
        .expect("`summed` for two entries");
    let body = &instance.body;
    let readers = crate::wire::readers::Collector::default();
    let bound: Vec<_> = (0..instance.signature.parameters.len()).collect();
    let site = crate::selection::Site {
        program: &program,
        instances: &instances,
        locals: &body.locals,
        statements: &body.statements,
        hoisted: &[],
        bound: &bound,
        is_connection: &|local| {
            body.locals[local].category == hgl_analyser::hir::ValueCategory::Connection
                || local < bound.len()
        },
        readers: &readers,
        unrolled: false,
        result: instance.signature.result.as_ref(),
        passes: crate::tests::PASSES,
    };
    let lowered = super::statement(&site, &body.statements[1], &body.statements[2..]);
    let [Step::Wire(made), Step::Each(each)] = lowered.steps.as_slice() else {
        panic!("the pack and the loop")
    };
    assert!(matches!(
        &made.what,
        Wired::Made { parts, .. } if matches!(&**parts, Parts::Entries(parts) if parts.len() == 2)
    ));
    assert!(matches!(
        each.over,
        Over::Positions {
            list: Ok(Operand::Temp { name: Temp(0) }),
            count: 2
        }
    ));
}

/// CTRL-5, CTRL-15: a `return` under a selection in a loop whose passes are
/// not known is refused where it stands, in the pass.
#[test]
fn a_pass_reports_what_it_cannot_express() {
    let program = program(&[("m.hgl", SOURCE)]);
    let lowered = At::new(&program, "loop_return", 0).lower(0);
    assert!(matches!(
        last(&each(&lowered).pass[0]),
        Step::Refused { error, .. } if error.reason == &crate::reasons::UNROLLED_RETURN
    ));
}

/// CTRL-2, CTRL-5, CTRL-14, EXPR-15, FN-16, TIME-10: the statements of a
/// branch say which captures reach a reference reader, and which of those
/// also need a value route. EXPR-2: an operand is routed with what is bound
/// where it is written, whatever a later one binds.
#[test]
fn a_branch_routes_its_captures_through_its_statements() {
    let program = program(&[(
        "m.hgl",
        r#"module m
struct P {
    x: f64
    y: f64
}
fn kept(ref x: f64) {
    when valid(x) { }
}
fn keptp(ref x: P) {
    when valid(x) { }
}
fn refined(b: bool, p: f64?) {
    if b { if p != null { kept(p) } }
}
fn placed(p: P, q: f64, b: bool) {
    var t = p
    if b {
        t.x = q
        keptp(t)
    }
}
fn returned(p: f64, q: f64, b: bool, const n: i64) -> f64 {
    var z = p
    if b {
        if n > 0 {
            z = q
            return p
        }
        kept(z)
    }
    return p
}
fn after(ref x: f64, y: f64) {
    when valid(x) { }
}
fn first(x: f64, y: f64) -> f64 => x
fn both(x: P, y: f64) {
    kept(x.x)
    keptp(x)
}
fn echo(x: f64) -> f64 => x
fn unless(ref x: f64, y: f64) -> f64 { when { return y } }
fn child(a: f64, ref w: f64, v: f64) -> f64 { when { return a + v } }
fn argument(p: f64, q: f64, b: bool, const n: i64) {
    var z = p
    if b {
        after(z, if n > 0 { z = q
            p } else { z = q
            p })
    }
}
fn argument_one_arm(p: f64, q: f64, b: bool, const n: i64) {
    var z = p
    if b {
        after(z, if n > 0 { z = q
            p } else { p })
    }
}
fn argument_selected(p: f64, q: f64, b: bool, c: bool) {
    var z = p
    if b {
        after(z, if c { z = q
            p } else { p })
    }
}
fn argument_ordinary(p: f64, q: f64, b: bool) {
    if b { after(p, p) } else { after(q, p) }
}
fn argument_apart(p: f64, q: f64, b: bool) {
    if b { ordinary(q) } else { kept(q) }
}
fn ordinary(x: f64) {
    when valid(x) { }
}
fn argument_graph(p: f64, b: bool) {
    if b { twice(p) }
}
fn twice(p: f64) { after(p, p) }
fn argument_inner(p: f64, q: f64, b: bool, const n: i64) {
    var z = p
    if b {
        after(z, echo(if n > 0 { z = q
            p } else { p }))
    }
}
fn argument_named(p: f64, q: f64, b: bool, const n: i64) {
    var z = p
    if b {
        after(y: (if n > 0 { z = q
            p } else { z = q
            p }), x: z)
    }
}
fn argument_returned(p: f64, q: f64, b: bool, const n: i64) {
    var z = p
    if b {
        kept(first(z, if n > 0 { z = q
            p } else { p }))
    }
}
fn argument_projected(p: P, q: P, v: f64, b: bool, const n: i64) {
    var z = p
    if b {
        both(z, if n > 0 { z = q
            v } else { v })
    }
}
fn mapped(p: f64, q: f64, xs: dict<str, f64>, b: bool, const n: i64) {
    var z = p
    if b {
        let l = map(fn(a: f64, w: f64, v: f64) => child(a, w, v), xs, z, if n > 0 { z = q
            p } else { p })
    }
}
fn captured(p: f64, q: f64, b: bool, const n: i64) {
    var z = p
    if b {
        let r = capture(unless, z, if n > 0 { z = q
            p } else { p })
    }
}
fn replaced(p: P, q: P, v: f64, b: bool, const n: i64) {
    var z = p
    if b {
        z.x = (if n > 0 { z = q
            v } else { z = q
            v })
        keptp(z)
    }
}
"#,
    )]);
    for (name, index, preserved, projected) in [
        // ERR-12: a refined local is the connection it names. CTRL-13: the test
        // for null is an ordinary reader of it.
        ("refined", 0, &["p"][..], &["p"][..]),
        // The other member is read from what is replaced.
        ("placed", 1, &["t"], &["t"]),
        // What the returning arm assigns reaches nothing after it.
        ("returned", 1, &["z"], &[]),
        ("argument", 1, &["z"], &[]),
        ("argument_one_arm", 1, &["z"], &[]),
        ("argument_selected", 1, &["z"], &[]),
        // CTRL-13: an ordinary reader beside a reference one takes the value,
        // directly, in one of the branches, or in a graph called there.
        ("argument_ordinary", 0, &["p", "q"], &["p"]),
        ("argument_apart", 0, &["q"], &["q"]),
        ("argument_graph", 0, &["p"], &["p"]),
        ("argument_inner", 1, &["z"], &[]),
        ("argument_named", 1, &["q"], &[]),
        ("argument_returned", 1, &["z"], &[]),
        ("argument_projected", 1, &["z"], &["z"]),
        ("mapped", 1, &["z"], &[]),
        ("captured", 1, &["z"], &[]),
        // GEN-21e.2: the part's value binds the root before it is read.
        ("replaced", 1, &["q"], &["q"]),
    ] {
        let at = At::new(&program, name, index);
        let lowered = at.lower(index);
        let routes = crate::references::preserved_inputs(
            &program,
            &at.instances,
            at.body,
            selected(&lowered),
        );
        let locals = |names: &[&str]| at.locals(names).into_iter().collect();
        assert_eq!(routes.preserved, locals(preserved), "{name}");
        assert_eq!(routes.projected, locals(projected), "{name}");
    }
}
