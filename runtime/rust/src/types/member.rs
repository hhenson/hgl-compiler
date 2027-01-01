//! A member of an enum that a program declares (TYPE-7).

use std::hash::{Hash, Hasher};

use crate::stored::registered;

/// A member of an enum, by its place in the declaration. The names and the numbers of
/// an enum's members are distinct, so two are equal where their places are. Generated
/// code has no type for each enum: that a comparison is of one enum was checked before.
#[derive(Clone, Copy, Debug, Default)]
pub struct Member {
    index: u32,
    /// With its enum's: `Side.buy`.
    name: &'static str,
}

registered! { [] Member { Self { index, name } } }

impl Member {
    /// The member at `index`, which a program names as `name`: `Side.buy`.
    pub const fn new(index: u32, name: &'static str) -> Self {
        Self { index, name }
    }

    /// Its place in the declaration.
    pub const fn index(self) -> u32 {
        self.index
    }

    /// Its own name, `buy`, for the path of a failure (ERR-4).
    pub fn name(self) -> &'static str {
        let own = self.name.rsplit_once('.');
        own.map_or(self.name, |(_, own)| own)
    }

    /// The member as the language writes it, `Side.buy` (TYPE-7).
    pub const fn text(self) -> &'static str {
        self.name
    }
}

impl PartialEq for Member {
    fn eq(&self, other: &Self) -> bool {
        self.index == other.index
    }
}

impl Eq for Member {}

impl Hash for Member {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.index.hash(state);
    }
}
