//! The analyser against GEN-3's two struct categories: `struct`, the
//! concrete structs, and `abstract struct`, the abstract ones, tested on
//! the static type during candidate selection, forwarded through a
//! generic's own requirement and quantified over a pack, with OPS-14's
//! two candidate constraints (#1071). Each test cites its rule.
//!
//! A finding is written `file:line:column category/code rule`.

use crate::common;

use common::{Checked, body, module};
use hgl_analyser::hir::{Callee, ExprKind, walk_statements};

/// GEN-3's example parent and children (hgl_spec, generics chapter,
/// `examples.abstract_category`), and OPS-14's two `compare_` candidate
/// constraints as `pair_kind`'s.
const LEGS: &str = concat!(
    "abstract struct Leg {}\n",
    "struct Fixed : Leg {\n",
    "    rate: f64\n",
    "}\n",
    "struct Timed : Leg {\n",
    "    rank: i64\n",
    "    at: zoned_datetime\n",
    "}\n",
    "enum Tag { first, second }\n",
    "operator ordered_field<T>(value: T) -> bool\n",
    "impl const fn ordered_field(value: i64) -> bool => true\n",
    "impl const fn ordered_field(value: f64) -> bool => true\n",
    "operator pair_kind<L, R>(lhs: L, rhs: R) -> str\n",
    "impl const fn pair_kind<S>(lhs: S, rhs: S) -> str\n",
    "    requires S in abstract struct => \"abstract\"\n",
    "impl const fn pair_kind<S>(lhs: S, rhs: S) -> str\n",
    "    requires S in struct && each T in field_types(S) { ordered_field(T) -> bool }\n",
    "    => \"concrete\"\n",
    "const fn only_struct<S>(value: S) -> bool requires S in struct => true\n",
    "const fn only_abstract<S>(value: S) -> bool requires S in abstract struct => true\n",
    "const fn any_struct<S>(value: S) -> bool\n",
    "    requires S in struct || S in abstract struct => true\n",
    "const fn only_enum<S>(value: S) -> bool requires S in enum => true\n",
);

/// The line of `LEGS` the first `pair_kind` candidate is declared on,
/// counted with the `module` line.
const ABSTRACT_CANDIDATE: usize = 15;
/// The line the second, concrete, candidate is declared on.
const CONCRETE_CANDIDATE: usize = 17;

/// `LEGS`, then `text` from its line 25.
fn legs(text: &str) -> Checked {
    module(&format!("{LEGS}{text}"))
}

/// The line of each candidate the body of `function` selects, in order.
/// The two `pair_kind` candidates have the same parameter types, so the
/// line tells them apart.
fn candidate_lines(checked: &Checked, function: &str) -> Vec<usize> {
    let mut found = Vec::new();
    walk_statements(&body(checked, function).statements, &mut |expression| {
        if let ExprKind::Call {
            callee:
                Callee::Candidate {
                    module,
                    declaration,
                    ..
                },
            ..
        } = &expression.kind
        {
            let at = checked.program.modules[*module].declarations[*declaration].at;
            found.push(checked.sources.file(at.file).line_number(at.span.start));
        }
    });
    found
}

/// GEN-3: "`requires T in struct` holds for every concrete struct type
/// (a struct that is not abstract) and no other, `requires T in abstract
/// struct` holds for every abstract struct type and no other". The
/// category is the static type's: `(Leg, Leg)` selects only the abstract
/// candidate whatever its values are, and `(Fixed, Fixed)` only the
/// concrete one, whose `field_types(Fixed)` is `f64` (GEN-10).
#[test]
fn the_static_type_selects_the_abstract_or_the_concrete_candidate() {
    let checked = legs(concat!(
        "const fn as_legs(lhs: Leg, rhs: Leg) -> str => pair_kind(lhs, rhs)\n",
        "const fn as_fixed(lhs: Fixed, rhs: Fixed) -> str => pair_kind(lhs, rhs)\n",
        "test selection {\n",
        "    let low = Fixed(rate: 1.0)\n",
        "    let london = Timed(rank: 1, at: @2026-09-03T09:30+01:00[Europe/London])\n",
        "    assert as_legs(low, london) == \"abstract\"\n",
        "    assert as_fixed(low, low) == \"concrete\"\n",
        "}\n",
    ));
    assert!(checked.findings.is_empty(), "{}", checked.report);
    assert_eq!(candidate_lines(&checked, "as_legs"), [ABSTRACT_CANDIDATE]);
    assert_eq!(candidate_lines(&checked, "as_fixed"), [CONCRETE_CANDIDATE]);
}

/// GEN-3, GEN-10, OPS-14: `Timed` is not in `abstract struct`, and its
/// `zoned_datetime` field has no `ordered_field`, so neither candidate
/// is admitted; nor is either for an enum or a scalar.
#[test]
fn a_concrete_struct_with_an_unordered_field_has_no_candidate() {
    assert_eq!(
        legs(concat!(
            "const fn timed(lhs: Timed, rhs: Timed) -> str => pair_kind(lhs, rhs)\n",
            "const fn tag(lhs: Tag, rhs: Tag) -> str => pair_kind(lhs, rhs)\n",
            "const fn number(lhs: i64, rhs: i64) -> str => pair_kind(lhs, rhs)\n",
        ))
        .summary(),
        [
            "m.hgl:25:50 operator/operator.no_candidate GEN-5",
            "m.hgl:26:44 operator/operator.no_candidate GEN-5",
            "m.hgl:27:47 operator/operator.no_candidate GEN-5",
        ]
    );
}

/// GEN-3, hgl_spec#293's probe turned round: with only a `requires S in
/// struct` candidate, two parameters typed as the abstract `Leg` have no
/// candidate, even where the values given are concrete children; the
/// concrete-only category still admits `Timed`.
#[test]
fn a_concrete_only_candidate_rejects_the_abstract_parent() {
    let text = concat!(
        "operator seen<L, R>(lhs: L, rhs: R) -> i64\n",
        "impl const fn seen<S>(lhs: S, rhs: S) -> i64\n",
        "    requires S in struct => 1\n",
        "const fn timed(lhs: Timed, rhs: Timed) -> i64 => seen(lhs, rhs)\n",
        "const fn as_legs(lhs: Leg, rhs: Leg) -> i64 => seen(lhs, rhs)\n",
    );
    assert_eq!(
        legs(text).summary(),
        ["m.hgl:29:48 operator/operator.no_candidate GEN-5"]
    );
}

/// GEN-3: "The two struct categories are disjoint; a requirement for a
/// struct of either kind writes `T in struct || T in abstract struct`."
/// Each category, the disjunction and `enum` are checked on their own:
/// each rejects what it does not hold for.
#[test]
fn each_category_holds_for_its_own_types_alone() {
    assert_eq!(
        legs(concat!(
            "const fn leg(value: Leg) -> bool => only_abstract(value) && any_struct(value)\n",
            "const fn fixed(value: Fixed) -> bool => only_struct(value) && any_struct(value)\n",
            "const fn tag(value: Tag) -> bool => only_enum(value)\n",
            "const fn leg_concrete(value: Leg) -> bool => only_struct(value)\n",
            "const fn fixed_abstract(value: Fixed) -> bool => only_abstract(value)\n",
            "const fn tag_struct(value: Tag) -> bool => any_struct(value)\n",
            "const fn leg_enum(value: Leg) -> bool => only_enum(value)\n",
            "const fn number(value: i64) -> bool => any_struct(value)\n",
        ))
        .summary(),
        [
            "m.hgl:28:46 constraint/requires.unmet GEN-3",
            "m.hgl:29:50 constraint/requires.unmet GEN-3",
            "m.hgl:30:44 constraint/requires.unmet GEN-3",
            "m.hgl:31:42 constraint/requires.unmet GEN-3",
            "m.hgl:32:40 constraint/requires.unmet GEN-3",
        ]
    );
}

/// GEN-3, GEN-7: a generic's own requirement is the evidence for the
/// call it forwards to. `abstract struct` proves `abstract struct` and
/// the disjunction, and not `struct`; the disjunction, and an `each`
/// over `field_types(S)` (GEN-10), prove a struct of either kind, and
/// neither category alone. A negated `struct` proves neither.
#[test]
fn a_forwarded_requirement_proves_only_its_own_category() {
    assert_eq!(
        legs(concat!(
            "const fn a<S>(value: S) -> bool requires S in abstract struct => only_abstract(value)\n",
            "const fn b<S>(value: S) -> bool requires S in abstract struct => any_struct(value)\n",
            "const fn c<S>(value: S) -> bool requires S in struct || S in abstract struct\n",
            "    => any_struct(value)\n",
            "const fn d<S>(value: S) -> bool\n",
            "    requires each T in field_types(S) { ordered_field(T) -> bool } => any_struct(value)\n",
            "const fn e<S>(value: S) -> bool requires S in abstract struct => only_struct(value)\n",
            "const fn f<S>(value: S) -> bool requires S in struct => only_abstract(value)\n",
            "const fn g<S>(value: S) -> bool requires S in struct || S in abstract struct\n",
            "    => only_struct(value)\n",
            "const fn h<S>(value: S) -> bool\n",
            "    requires each T in field_types(S) { ordered_field(T) -> bool } => only_abstract(value)\n",
            "const fn i<S>(value: S) -> bool requires !(S in struct) => any_struct(value)\n",
        ))
        .summary(),
        [
            "m.hgl:31:66 constraint/requires.unmet GEN-3",
            "m.hgl:32:57 constraint/requires.unmet GEN-3",
            "m.hgl:34:8 constraint/requires.unmet GEN-7",
            "m.hgl:36:71 constraint/requires.unmet GEN-7",
            "m.hgl:37:60 constraint/requires.unmet GEN-7",
        ]
    );
}

/// GEN-3, GEN-10: a negated category holds for the other struct kind: a
/// `Leg` is not in `struct`, and a `Fixed` is not in `abstract struct`.
#[test]
fn a_negated_category_admits_the_other_struct_kind() {
    assert_eq!(
        legs(concat!(
            "const fn not_concrete<S>(value: S) -> bool requires !(S in struct) => true\n",
            "const fn not_abstract<S>(value: S) -> bool requires !(S in abstract struct) => true\n",
            "const fn leg(value: Leg) -> bool => not_concrete(value)\n",
            "const fn fixed(value: Fixed) -> bool => not_abstract(value)\n",
            "const fn fixed_concrete(value: Fixed) -> bool => not_concrete(value)\n",
            "const fn leg_abstract(value: Leg) -> bool => not_abstract(value)\n",
        ))
        .summary(),
        [
            "m.hgl:29:50 constraint/requires.unmet GEN-3",
            "m.hgl:30:46 constraint/requires.unmet GEN-3",
        ]
    );
}

/// GEN-3, GEN-10, GEN-17: a category asserted of each member of a pack
/// is evidence for each guaranteed member and for a forwarded pack, the
/// abstract category and the disjunction included.
#[test]
fn a_quantified_category_is_kept_apart_for_each_member() {
    assert_eq!(
        legs(concat!(
            "const fn parents<...Ts>(value: tuple<...Ts>) -> bool\n",
            "    requires each T in types(Ts) { T in abstract struct } => true\n",
            "const fn structures<...Ts>(value: tuple<...Ts>) -> bool\n",
            "    requires each T in types(Ts) { T in struct || T in abstract struct } => true\n",
            "const fn forwarded<...Us>(value: tuple<...Us>) -> bool\n",
            "    requires each U in types(Us) { U in abstract struct } => parents(value)\n",
            "const fn widened<...Us>(value: tuple<...Us>) -> bool\n",
            "    requires each U in types(Us) { U in abstract struct } => structures(value)\n",
            "const fn first<...Us{1:*}>(value: tuple<...Us>) -> bool\n",
            "    requires each U in types(Us) { U in abstract struct } => only_abstract(value[0])\n",
            "const fn legs(lhs: Leg, rhs: Leg) -> bool => parents((lhs, rhs))\n",
            "const fn mixed(lhs: Leg, rhs: Fixed) -> bool => structures((lhs, rhs))\n",
            "const fn concrete(lhs: Fixed) -> bool => parents((lhs,))\n",
            "const fn narrowed<...Us>(value: tuple<...Us>) -> bool\n",
            "    requires each U in types(Us) { U in struct || U in abstract struct } => parents(value)\n",
            "const fn wrong_member<...Us{1:*}>(value: tuple<...Us>) -> bool\n",
            "    requires each U in types(Us) { U in abstract struct } => only_struct(value[0])\n",
        ))
        .summary(),
        [
            "m.hgl:37:42 constraint/requires.unmet GEN-3",
            "m.hgl:39:77 constraint/requires.unmet GEN-7",
            "m.hgl:41:62 constraint/requires.unmet GEN-3",
        ]
    );
}

/// GEN-10, CTRL-15: a loop over the fields of a value whose generic type
/// is an abstract struct is read as one over a struct's, and so is one
/// whose type is a struct of either kind.
#[test]
fn a_field_loop_reads_an_abstract_struct_parameter() {
    let checked = legs(concat!(
        "const fn names<S>(value: S) -> str requires S in abstract struct {\n",
        "    var text = \"\"\n",
        "    for name in value { text += name }\n",
        "    return text\n",
        "}\n",
        "const fn either<S>(value: S) -> str requires S in struct || S in abstract struct {\n",
        "    var text = \"\"\n",
        "    for name in value { text += name }\n",
        "    return text\n",
        "}\n",
        "const fn leg(value: Leg) -> str => names(value) + either(value)\n",
    ));
    assert!(checked.findings.is_empty(), "{}", checked.report);
}
