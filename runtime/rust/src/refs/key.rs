//! The key by which a node names an entry (TIME-10), whatever type it has. A
//! designation says of what type the endpoint is, and not of what type the key.

use std::any::Any;
use std::sync::Arc;

use crate::stored::registered;
use crate::table::endpoint::Key;

/// A key of a type that whoever holds it does not know.
pub(crate) trait AnyKey: Any + Send + Sync {
    /// Whether `other` is an equal key of the same type.
    fn same(&self, other: &dyn Any) -> bool;
}

impl<K: Key> AnyKey for K {
    fn same(&self, other: &dyn Any) -> bool {
        other.downcast_ref::<K>().is_some_and(|other| other == self)
    }
}

/// A key in the result of a node. A number lies in it. One of another type may
/// be of any size, so it has an allocation, which the copies share.
#[derive(Clone)]
pub(crate) enum HeldKey {
    Number(i64),
    Other(Arc<dyn AnyKey>),
}

registered! {
    [] HeldKey { Self::Number(number), Self::Other(key) }
}

impl HeldKey {
    pub(crate) fn new<K: Key>(key: K) -> Self {
        // The compiler knows the answer for each `K`.
        let any: &dyn Any = &key;
        if let Some(number) = any.downcast_ref::<i64>() {
            return HeldKey::Number(*number);
        }
        HeldKey::Other(Arc::new(key))
    }

    /// The key, for one who knows its type.
    pub(crate) fn any(&self) -> &dyn Any {
        match self {
            HeldKey::Number(number) => number,
            HeldKey::Other(key) => &**key,
        }
    }

    pub(crate) fn number(&self) -> Option<i64> {
        match self {
            HeldKey::Number(number) => Some(*number),
            HeldKey::Other(_) => None,
        }
    }
}

impl PartialEq for HeldKey {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (HeldKey::Number(one), HeldKey::Number(other)) => one == other,
            (HeldKey::Other(one), HeldKey::Other(_)) => one.same(other.any()),
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::HeldKey;
    use crate::types::Str;

    /// TYPE-1. Keys are equal by their value, and only within one type.
    #[test]
    fn keys_are_equal_by_type_and_value() {
        let text = |text: &str| HeldKey::new(Str::from(text));
        assert!(HeldKey::new(1_i64) == HeldKey::new(1_i64));
        assert!(HeldKey::new(1_i64) != HeldKey::new(2_i64));
        assert!(text("1") == text("1"));
        assert!(text("1") != text("2"));
        assert!(text("1") != HeldKey::new(1_i64));
        assert!(text("1") != HeldKey::new(true));
        assert_eq!(HeldKey::new(7_i64).number(), Some(7));
        assert_eq!(text("7").number(), None);
        let held = text("7");
        let held = held.any().downcast_ref::<Str>();
        assert!(held.is_some_and(|held| held.as_str() == "7"));
    }
}
