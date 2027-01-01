//! Which scalar has which role, as the compiler sees it. `roles!` writes these
//! implementations, so the table here is written by hand and shows a change of it.

use std::marker::PhantomData;

use hgl_value_rules::compare::CmpResult;
use hgl_value_rules::temporal::{CivilDateTime, Date, DateTime, Duration, Time};
use hgl_value_rules::tenors::Tenor;

use super::lifted::Scalar;
use crate::mesh::Moving;
use crate::types::{Member, Str};
use crate::{BranchResult, Selector, Stored};

/// Whether `$ty` implements `$role`. A constant of the type itself is found before one of
/// a trait, and it is there only where the bound holds.
macro_rules! has {
    ($ty:ty: $role:ident) => {{
        struct Probe<T>(PhantomData<T>);
        trait Otherwise {
            const HAS: bool = false;
        }
        impl<T> Otherwise for Probe<T> {}
        impl<T: $role> Probe<T> {
            const HAS: bool = true;
        }
        <Probe<$ty>>::HAS
    }};
}

/// A line for each type, with the roles it has.
macro_rules! table {
    ($($ty:ty),* $(,)?) => {
        [$((stringify!($ty), [
            ("Stored", has!($ty: Stored)),
            ("Moving", has!($ty: Moving)),
            ("Scalar", has!($ty: Scalar)),
            ("Selector", has!($ty: Selector)),
            ("BranchResult", has!($ty: BranchResult)),
            ("nullable", has!(Option<$ty>: BranchResult)),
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
#[allow(dead_code, reason = "a probe is only asked for its constant")]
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
