//! Rust for the numbers and the names of an enum's members (TYPE-7, OPS-6, OPS-7), in value
//! code and for a lifted call (`graphs::lifted`), and for a member that a native of core
//! takes.
//!
//! The engine has a member as its place in the declaration. A number can be written there,
//! so the place is not the number:
//!
//! ```text
//! enum Side { buy = 4, sell = 7 }
//! convert<i64>(side)     ([4, 7] as [i64; 2])[(side).index() as usize]
//! convert<Side>(n)       Outcome::numbered(match n { 4_i64 => Some(..), .., _ => None })
//! ```

use std::fmt::Write as _;

use hgl_analyser::{Argument, Detail, EnumMember, Program, Type};
use hgl_lower::code::Call;

use super::Writer;
use super::repr::Repr;
use crate::composites::OUTCOME;
use crate::graphs::{CMP, STR, comparison_member, enum_member, single_type};
use crate::names::type_name;
use crate::program::place;

/// The members of the enum `ty`, and where it is declared.
fn members<'p>(program: &'p Program, ty: &Type) -> Option<(&'p [EnumMember], (usize, usize))> {
    let Type::Named {
        module,
        declaration,
        ..
    } = ty
    else {
        return None;
    };
    let Detail::Enum(read) = &program.modules[*module].details[*declaration] else {
        return None;
    };
    Some((&read.members, (*module, *declaration)))
}

/// The place of `member`, an expression of the enum `ty`, as a Rust index.
fn index(ty: &Type, member: &str) -> String {
    // OPS-3. Core's outcome of a comparison has a Rust enum of its own.
    if single_type(ty) == Some(CMP) {
        format!("({member}) as usize")
    } else {
        format!("({member}).index() as usize")
    }
}

/// OPS-6. The number of `member`, a Rust expression of the enum `ty`. `None` where a number
/// is not known, and for a type that is no enum.
pub(crate) fn number_of(program: &Program, ty: &Type, member: &str) -> Option<String> {
    let (members, _) = members(program, ty)?;
    let numbers = members.iter().map(|member| member.value);
    let numbers = numbers.collect::<Option<Vec<i64>>>()?;
    if single_type(ty) == Some(CMP) {
        return Some(format!("({member}).number()"));
    }
    if (0..).zip(&numbers).all(|(place, number)| place == *number) {
        return Some(format!("i64::from(({member}).index())"));
    }
    let count = numbers.len();
    let index = index(ty, member);
    Some(format!("({numbers:?} as [i64; {count}])[{index}]"))
}

/// OPS-6. The name of `member`, a Rust expression of the enum `ty`, as a `str`.
pub(crate) fn name_of(program: &Program, ty: &Type, member: &str) -> Option<String> {
    let (members, _) = members(program, ty)?;
    let names: Vec<_> = members.iter().map(|member| &*member.name).collect();
    let (count, index) = (names.len(), index(ty, member));
    Some(format!(
        "{STR}::from(({names:?} as [&str; {count}])[{index}])"
    ))
}

/// OPS-7. The member of the enum `ty` that has the number `number`, a Rust expression, as
/// an `Outcome`.
pub(crate) fn member_of(program: &Program, ty: &Type, number: &str) -> Option<String> {
    let (members, of) = members(program, ty)?;
    let held = single_type(ty)?;
    let mut arms = String::new();
    for (place, member) in members.iter().enumerate() {
        let made = if held == CMP {
            comparison_member(place)
        } else {
            enum_member(program, of, place)
        };
        let _ = write!(arms, "{}_i64 => Some({made}), ", member.value?);
    }
    Some(format!(
        "{{ let temp3: i64 = {number}; \
         {OUTCOME}::numbered(match temp3 {{ {arms}_ => None::<{held}> }}) }}"
    ))
}

/// The Rust enum of `hgl_value_rules` that a native of core takes for `ty`, one of core's,
/// and its members in the order of the declaration.
fn ruled(program: &Program, core: Option<usize>, ty: &Type) -> Option<(String, String)> {
    let Type::Named { name, .. } = ty else {
        return None;
    };
    let (members, (module, _)) = members(program, ty)?;
    let part = match name.as_str() {
        "Rounding" => "convert",
        "ByteOrder" => "bytes",
        "ClosedEnds" => "slices",
        _ => return None,
    };
    let path = format!("::hgl_value_rules::{part}::{name}");
    let members: Vec<_> = members
        .iter()
        .map(|member| format!("{path}::{}", type_name(&member.name)))
        .collect();
    (core == Some(module)).then(|| (path, members.join(", ")))
}

impl Writer<'_> {
    /// The type of a native's parameter for the enum `ty` of core, and `member`, a Rust
    /// expression, as a value of it.
    pub(super) fn ruled_member(&self, ty: &Type, member: &str) -> Option<(String, String)> {
        let (path, members) = ruled(self.lowered.program, self.names.core, ty)?;
        Some((path, format!("[{members}][{}]", index(ty, member))))
    }

    /// OPS-4, TEN-8. The number of the member that `call` is given.
    pub(super) fn member_number(&mut self, call: &Call, depth: usize) -> Option<String> {
        let [argument] = call.arguments.as_slice() else {
            return None;
        };
        let ty = &argument.value.ty;
        let program = self.lowered.program;
        members(program, ty)?;
        let member = self.value(&argument.value, depth);
        number_of(program, ty, &member)
    }

    /// OPS-7. The member of the number that `call`, a `convert` to an enum, is given: a
    /// `result`, or where it `fails` the member itself.
    pub(super) fn numbered_member(
        &mut self,
        call: &Call,
        fails: bool,
        depth: usize,
    ) -> Option<String> {
        let ([argument], [Argument::Type(ty), ..]) =
            (call.arguments.as_slice(), call.generics.as_slice())
        else {
            return None;
        };
        let number = self.argument(argument, &Repr::Scalar("i64"), depth);
        let made = member_of(self.lowered.program, ty, &number)?;
        if !fails {
            return Some(made);
        }
        let at = place(self.lowered, self.module, call.site);
        Some(format!("({made}).taken({at})?"))
    }
}
