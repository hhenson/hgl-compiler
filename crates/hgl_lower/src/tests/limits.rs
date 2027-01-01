//! The limits that the caller of lowering gives (FN-17, CTRL-5).

use hgl_diagnostics::Diagnostics;

use super::{LIMITS, PASSES, program};
use crate::limits::check;
use crate::{Limits, Lowered};

/// The numbers of `limits`, which has no equality of its own.
fn numbers(limits: &Limits) -> [usize; 5] {
    let callable = limits.callable;
    [
        callable.size,
        callable.total,
        callable.depth,
        callable.growth,
        limits.returning_passes,
    ]
}

/// FN-17, CTRL-5: what a command that gives no limits lowers under.
#[test]
fn the_default_limits() {
    assert_eq!(
        numbers(&Limits::default()),
        [200_000, 2_000_000, 512, 64, 128]
    );
}

/// FN-17, CTRL-5, UNIT-14: lowering keeps the limits it was given, for each
/// application too, and the older entry gives the same value.
#[test]
fn lowering_keeps_the_limits_it_is_given() {
    let lib = "module lib\nexport operator o(x: i64) -> i64\nexport const base: i64 = o(3)\n";
    let app = |name: &str, by: i64| {
        format!(
            "application {name}\nuse lib::{{o, base}}\nimpl const fn o(x: i64) -> i64 => x * {by}\nfn g() -> i64 => base\neval g()\n"
        )
    };
    let (p, q) = (app("p", 1), app("q", 7));
    let source = program(&[("lib.hgl", lib), ("p.hgl", &p), ("q.hgl", &q)]);
    let limits = Limits {
        callable: LIMITS,
        returning_passes: PASSES + 1,
    };
    let (mut reports, mut older_reports) = (Diagnostics::new(), Diagnostics::new());
    let lowered = Lowered::of(&source, &limits, &mut reports);
    let older = crate::lower(&source, LIMITS, PASSES + 1, &mut older_reports);
    for lowered in [&lowered, &older] {
        assert_eq!(lowered.other_applications.len(), 1);
        for view in std::iter::once(lowered).chain(&lowered.other_applications) {
            assert_eq!(numbers(view.limits()), numbers(&limits));
        }
    }
    assert_eq!(reports, older_reports);
    let printed = |lowered: &Lowered| {
        let mut text = crate::print::lowered(lowered);
        text.push_str(&crate::print::graphs(lowered, None));
        text
    };
    assert_eq!(printed(&lowered), printed(&older));
}

/// ERR-10, FN-3: a check reports a dropped call, as the older entry does.
#[test]
fn a_check_reports_what_the_older_entry_does() {
    let source = program(&[(
        "m.hgl",
        "module m\nfn charge(x: i64) -> i64 { when { return x + 1 } }\nfn invoice(x: i64) -> i64 {\n    charge(x)\n    return x\n}\n",
    )]);
    let (mut reports, mut older) = (Diagnostics::new(), Diagnostics::new());
    check(&source, &Limits::default(), &mut reports);
    let Limits {
        callable,
        returning_passes,
    } = Limits::default();
    crate::check_program(&source, callable, returning_passes, &mut older);
    assert_eq!(reports.len(), 1, "{reports:?}");
    assert_eq!(reports, older);
}
