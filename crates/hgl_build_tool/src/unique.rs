//! Strict JSON maps for the build tool's example and output manifests.

use serde::Deserialize;
use serde::de::{Error, MapAccess, Visitor};
use std::collections::BTreeMap;
use std::fmt;
use std::marker::PhantomData;

/// Reject repeated variable keys just as derived structs reject repeated fields.
pub(crate) fn read<'de, D: serde::Deserializer<'de>, T: Deserialize<'de>>(
    d: D,
) -> std::result::Result<BTreeMap<String, T>, D::Error> {
    // The visitor carries the value type without holding a value.
    struct Entries<T>(PhantomData<T>);
    impl<'de, T: Deserialize<'de>> Visitor<'de> for Entries<T> {
        type Value = BTreeMap<String, T>;

        fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str("an object with unique keys")
        }

        fn visit_map<M: MapAccess<'de>>(
            self,
            mut map: M,
        ) -> std::result::Result<Self::Value, M::Error> {
            let mut entries = BTreeMap::new();
            while let Some(key) = map.next_key::<String>()? {
                if entries.contains_key(&key) {
                    return Err(M::Error::custom(format!("repeated key {key}")));
                }
                entries.insert(key, map.next_value()?);
            }
            Ok(entries)
        }
    }
    d.deserialize_map(Entries(PhantomData))
}
