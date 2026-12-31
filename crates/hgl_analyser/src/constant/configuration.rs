//! Core numeric options in the analyser's constant reader. Unknown
//! configurations still go through the ordinary check for local names.

use super::{
    At, BinaryOperator, ConstantValue, CoreName, Fault, Head, Literal, Location, Operand, Role,
    Scalar, Scope, Term, Type, Typed, binary_type, configured_value, fold_binary, names_enum,
    operand, operator_token, rules, value, walk,
};

/// NUM-3, NUM-12: the explicit zero policy of a Core division.
/// Enum numbering runs before the signatures of operators are read.
fn zero_policy(at: At, scope: &Scope) -> Option<String> {
    let Term::Apply { inputs, .. } = at.term() else {
        return None;
    };
    // The configuration stands between the two operands (EXPR-10).
    let [_, option, _] = inputs.as_slice() else {
        return None;
    };
    if !matches!(&option.role, Role::Configuration(label) if label.text.as_ref() == "zero") {
        return None;
    }
    // TYPE-7, EXPR-1: both spellings project the same member, even
    // through parentheses. The base, if written, must bind to Core's
    // enum (UNIT-11). Its member numbers are not yet available here.
    let policy = at.to(walk::ungrouped(at.body, option.value));
    let core_policy = |(module, declaration): (usize, usize)| {
        Some(module) == scope.program.core()
            && scope.program.modules[module].declarations[declaration].name == "ZeroPolicy"
    };
    if matches!(
        policy.term(),
        Term::Apply {
            head: Head::Identity(CoreName::GetAttr),
            ..
        }
    ) {
        if let Some(base) = operand(policy, Operand::Base) {
            let base = policy.to(walk::ungrouped(policy.body, base.value));
            if !core_policy(names_enum(base, scope)?) {
                return None;
            }
        }
        let key = operand(policy, Operand::Key)?;
        if let Term::Atom(Literal::Member(name)) = policy.to(key.value).term() {
            return Some(name.to_string());
        }
    }
    // UNIT-13: a named policy selects the same operation as its member.
    let ConstantValue::Member(member) = value(policy, None, scope).ok()?.value else {
        return None;
    };
    core_policy(member.of?.declared).then_some(member.name)
}

/// NUM-3, NUM-9, NUM-12: apply a known zero policy before falling back
/// to an operator whose configuration this reader cannot evaluate.
pub(super) fn configured_binary(
    at: At,
    scope: &Scope,
    operator: BinaryOperator,
    left: Typed,
    right: Typed,
) -> Result<Typed, Fault> {
    use BinaryOperator as Op;
    use ConstantValue as V;
    let numeric = |read: &Typed| matches!(read.ty, Some(Type::Scalar(Scalar::I64 | Scalar::F64)));
    if matches!(operator, Op::Equal | Op::NotEqual) && numeric(&left) && numeric(&right) {
        return tolerated(at, scope, operator, &left, &right);
    }
    let failed = left.failed || right.failed;
    let unknown = || {
        let mut read = configured_value(at, scope, None)?;
        read.failed = failed;
        Ok(read)
    };
    if !matches!(operator, Op::Divide | Op::FloorDivide | Op::Modulo) {
        return unknown();
    }
    let Some(ty) = binary_type(operator, left.ty.as_ref(), right.ty.as_ref()) else {
        return unknown();
    };
    let float = ty == Type::Scalar(Scalar::F64);
    let zero = matches!(right.value, V::Int(0) | V::Duration(0) | V::Float(0.0));
    match zero_policy(at, scope).as_deref() {
        Some("error") => {
            // ERR-9: only a zero divisor becomes result data. Keep any
            // operand failure and checked overflow, including MIN // -1.
            let mut read = Typed::unevaluated(Some(Type::Result {
                value: Box::new(ty),
                error: Box::new(Type::Error),
            }));
            read.invalid_operands = left.invalid_operands || right.invalid_operands;
            read.failed = failed || (!zero && fold_binary(operator, left, right).failed);
            Ok(read)
        }
        Some("fail") if float && zero => Ok(Typed {
            failed: true,
            ..Typed::unevaluated(Some(ty))
        }),
        Some("nan")
            if float && zero && matches!(left.value, V::Float(_) | V::Int(_) | V::Duration(_)) =>
        {
            Ok(Typed {
                failed,
                ..Typed::scalar(V::Float(f64::NAN), Scalar::F64)
            })
        }
        Some("nan" | "ieee") if !float && numeric(&left) && numeric(&right) => {
            let symbol = operator_token(at).ok_or(Fault::Reported)?;
            Err(Fault::IntegerZeroPolicy(Location::new(
                scope.file,
                symbol.span,
            )))
        }
        Some("ieee") if float => Ok(fold_binary(operator, left, right)),
        Some("fail") if !float => Ok(fold_binary(operator, left, right)),
        // A symbolic divisor could still be zero after substitution.
        Some("fail" | "nan")
            if float
                && !zero
                && matches!(right.value, V::Int(_) | V::Float(_) | V::Duration(_)) =>
        {
            Ok(fold_binary(operator, left, right))
        }
        _ => unknown(),
    }
}

/// NUM-4, NUM-11: evaluate numeric equality with Core tolerances.
/// Keep mixed inputs exact even when the integer exceeds 2^53.
fn tolerated(
    at: At,
    scope: &Scope,
    operator: BinaryOperator,
    left: &Typed,
    right: &Typed,
) -> Result<Typed, Fault> {
    use ConstantValue as V;
    use rules::compare::{eq_f64, eq_i64, eq_i64_f64};
    let Term::Apply { inputs, .. } = at.term() else {
        return Err(Fault::NotConstant);
    };
    let mut abs = 0.0;
    let mut rel = 0.0;
    let mut read = Typed::unevaluated(Some(Type::Scalar(Scalar::Bool)));
    read.failed = left.failed || right.failed;
    let mut known = true;
    for input in inputs {
        let Role::Configuration(label) = &input.role else {
            continue;
        };
        let setting = match label.text.as_ref() {
            "abs" => &mut abs,
            "rel" => &mut rel,
            _ => return configured_value(at, scope, None),
        };
        let option = value(at.to(input.value), Some(&Type::Scalar(Scalar::F64)), scope)?;
        read.failed |= option.failed;
        match option.value {
            V::Float(v) => *setting = v,
            _ => known = false,
        }
    }
    if !known || read.failed {
        return Ok(read);
    }
    let equal = match (&left.value, &right.value) {
        (V::Int(a), V::Int(b)) => eq_i64(*a, *b, abs, rel),
        (V::Float(a), V::Float(b)) => eq_f64(*a, *b, abs, rel),
        (V::Int(a), V::Float(b)) | (V::Float(b), V::Int(a)) => eq_i64_f64(*a, *b, abs, rel),
        _ => return Ok(read),
    };
    match equal {
        Ok(equal) => read.value = V::Bool(equal == (operator == BinaryOperator::Equal)),
        Err(_) => read.failed = true,
    }
    Ok(read)
}
