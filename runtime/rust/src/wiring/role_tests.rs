//! Which scalar has which role, as the compiler sees it. `roles!` writes these
//! implementations, so the table here is written by hand and shows a change of it.

use hgl_value_rules::compare::CmpResult;
use hgl_value_rules::temporal::{CivilDateTime, Date, DateTime, Duration, Time};
use hgl_value_rules::tenors::Tenor;

use super::lifted::Scalar;
use crate::mesh::Moving;
use crate::types::{Member, Str};
use crate::{BranchResult, Selector, Stored, implements};

/// A line for each type, with the roles it has.
macro_rules! table {
    ($($ty:ty),* $(,)?) => {
        [$((stringify!($ty), [
            ("Stored", implements!($ty: Stored)),
            ("Moving", implements!($ty: Moving)),
            ("Scalar", implements!($ty: Scalar)),
            ("Selector", implements!($ty: Selector)),
            ("BranchResult", implements!($ty: BranchResult)),
            ("nullable", implements!(Option<$ty>: BranchResult)),
        ])),*]
        .map(|(name, roles)| {
            let has = roles.iter().filter(|(_, has)| *has);
            let has: Vec<_> = has.map(|(role, _)| *role).collect();
            format!("{name}: {}", has.join(" "))
        })
        .join("\n")
    };
}

#[test]
fn each_scalar_has_its_roles() {
    let table = table!(
        (),
        CmpResult,
        bool,
        i64,
        f64,
        Str,
        Member,
        Date,
        Time,
        DateTime,
        CivilDateTime,
        Duration,
        Tenor,
    );
    println!("{table}");
    assert_eq!(
        table,
        "\
(): Stored Moving Scalar BranchResult
CmpResult: Stored Moving Scalar Selector BranchResult
bool: Stored Moving Scalar Selector BranchResult nullable
i64: Stored Moving Scalar Selector BranchResult nullable
f64: Stored Moving Scalar BranchResult nullable
Str: Stored Moving Selector BranchResult nullable
Member: Stored Moving Scalar Selector BranchResult nullable
Date: Stored Moving Scalar BranchResult nullable
Time: Stored Moving Scalar BranchResult nullable
DateTime: Stored Moving Scalar BranchResult nullable
CivilDateTime: Stored Moving Scalar BranchResult nullable
Duration: Stored Moving Scalar BranchResult nullable
Tenor: Stored Moving"
    );
}
