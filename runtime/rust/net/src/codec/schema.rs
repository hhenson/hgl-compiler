//! Channel setup. Each node is a labelled row followed by its children
//! and a zero byte. Comparing rows in order needs no peer-supplied stack.

use super::{Codec, Settings, limit};
use crate::Error;
use crate::wire::{Reader, Writer};

/// A type description shared by sender and receiver (#3531, #3614).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Type<'a> {
    /// A truth value.
    Bool,
    /// A signed 64-bit integer.
    I64,
    /// Binary64 with all bits preserved.
    F64,
    /// UTF-8.
    Text,
    /// An arbitrary byte string.
    Bytes,
    /// Absent or one value.
    Optional(&'a Self),
    /// Anonymous record with ordered, uniquely named fields.
    Struct(&'a [(&'a str, Self)]),
    /// An HGL struct. Its identity and all fields must match at open
    /// (hgl_std#127, 190475 and 190556), even with a custom codec.
    QualifiedStruct {
        /// Dot-separated module path.
        module: &'a str,
        /// Type name within the module.
        name: &'a str,
        /// Fields in declaration order.
        fields: &'a [(&'a str, Self)],
    },
    /// A fixed number of like elements.
    List(u32, &'a Self),
    /// Unique elements.
    Set(&'a Self),
    /// Unique keys with values.
    Dict(&'a Self, &'a Self),
    /// A tag in declaration order.
    Enum(&'a [&'a str]),
    /// Program type that requires a codec.
    Named(&'a str),
}

/// A rejected descriptor. The path starts at the local root `$`.
#[derive(Debug, PartialEq, Eq)]
pub struct Difference {
    /// First differing field, case or component.
    pub path: String,
    /// Local field, type and representation.
    pub local: String,
    /// Corresponding description from the peer.
    pub remote: String,
}

/// The local description and its caller-owned overrides, prepared once.
pub struct Schema<'a> {
    pub(super) root: Type<'a>,
    pub(super) settings: Settings,
    table: &'a [(Type<'a>, &'a dyn Codec)],
    // True at depths where a key can occur. Prepare only those buffers.
    pub(super) keyed: Vec<bool>,
    bytes: Vec<u8>,
    fingerprint: u64,
}

impl<'a> Schema<'a> {
    /// Bind codecs by type, including inside composite types.
    /// Reject ambiguous bindings and descriptions outside the local budgets.
    pub fn new(
        root: Type<'a>,
        table: &'a [(Type<'a>, &'a dyn Codec)],
        settings: Settings,
    ) -> Result<Self, Error> {
        for (i, (ty, codec)) in table.iter().enumerate() {
            if matches!(codec.name(), "" | "hgl") || table[..i].iter().any(|(k, _)| k == ty) {
                return Err(Error::Malformed("codec table"));
            }
        }
        let mut schema = Self {
            root,
            settings,
            table,
            bytes: Vec::new(),
            keyed: Vec::new(),
            fingerprint: 0,
        };
        schema.describe("$", schema.root, 1, false)?;
        // FNV-1a 64 over the canonical bytes. Only a shortcut, never a
        // certificate that an incoming value is safe.
        schema.fingerprint = schema.bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, b| {
            (h ^ u64::from(*b)).wrapping_mul(0x100_0000_01b3)
        });
        Ok(schema)
    }

    /// The eight bytes sent at open, in wire order.
    pub fn fingerprint(&self) -> [u8; 8] {
        self.fingerprint.to_be_bytes()
    }

    /// Equal fingerprints need no second exchange. Otherwise send these
    /// bytes and compare the peer's reply with [Self::compare].
    pub fn descriptor(&self, peer: [u8; 8]) -> Option<&[u8]> {
        (peer != self.fingerprint()).then_some(&self.bytes)
    }

    pub(super) fn lookup(&self, ty: Type<'_>) -> Option<&'a dyn Codec> {
        self.table.iter().find(|(k, _)| *k == ty).map(|(_, c)| *c)
    }

    fn row(
        &mut self,
        field: &str,
        kind: &str,
        detail: &str,
        format: (&str, u32),
    ) -> Result<(), Error> {
        let max = self.settings.descriptor_bytes as usize;
        let mut row = Writer::new();
        row.u8(1);
        for text in [field, kind, detail, format.0] {
            limit(text.len(), max)?;
            row.bytes(text.as_bytes());
        }
        row.u32(format.1);
        self.bytes.extend(row.finish());
        limit(self.bytes.len(), max)
    }

    fn describe(
        &mut self,
        field: &str,
        ty: Type<'a>,
        depth: usize,
        in_key: bool,
    ) -> Result<(), Error> {
        limit(depth, self.settings.depth)?;
        // TYPE-14 forbids a nullable key or member, but permits nullable fields.
        if matches!(
            ty,
            Type::Set(Type::Optional(_)) | Type::Dict(Type::Optional(_), _)
        ) {
            return Err(Error::Malformed("nullable key"));
        }
        // TYPE-1 applies through all descendants, even with a codec override.
        if in_key && ty == Type::F64 {
            return Err(Error::Malformed("key.unstable"));
        }
        if self.keyed.len() < depth {
            self.keyed.push(false);
        }
        self.keyed[depth - 1] |= matches!(ty, Type::Set(_) | Type::Dict(..));
        let codec = self.lookup(ty);
        // Only these default codecs can emit Change::AddDelta. A format 1
        // peer would accept the descriptor and then reject that marker.
        let version = match ty {
            Type::Dict(..)
            | Type::Struct(_)
            | Type::QualifiedStruct { .. }
            | Type::List(..)
            | Type::Optional(_) => 2,
            _ => 1,
        };
        let format = codec.map_or(("hgl", version), |c| (c.name(), c.format()));
        let detail_text;
        let (kind, detail) = match ty {
            Type::Bool => ("bool", ""),
            Type::I64 => ("i64", ""),
            Type::F64 => ("f64", ""),
            Type::Text => ("text", ""),
            Type::Bytes => ("bytes", ""),
            Type::Enum(_) => ("enum", ""),
            Type::Named(name) if codec.is_some() && !name.is_empty() => ("named", name),
            Type::Named(_) => return Err(Error::Malformed("missing codec")),
            Type::Optional(_) => ("optional", ""),
            Type::Struct(_) => ("struct", ""),
            Type::QualifiedStruct { module, name, .. } => {
                // The last dot always separates module from type. An
                // anonymous row keeps its original empty detail.
                let max = self.settings.descriptor_bytes as usize;
                limit(
                    module.len().saturating_add(1).saturating_add(name.len()),
                    max,
                )?;
                if module.split('.').any(str::is_empty) || name.is_empty() || name.contains('.') {
                    return Err(Error::Malformed("qualified struct"));
                }
                detail_text = format!("{module}.{name}");
                ("struct", detail_text.as_str())
            }
            Type::List(n, _) => {
                limit(n as usize, self.settings.entries as usize)?;
                detail_text = n.to_string();
                ("list", detail_text.as_str())
            }
            Type::Set(_) => ("set", ""),
            Type::Dict(_, _) => ("dict", ""),
        };
        self.row(field, kind, detail, format)?;
        match ty {
            Type::Struct(fields) | Type::QualifiedStruct { fields, .. } => {
                limit(fields.len(), self.settings.entries as usize)?;
                for (i, &(name, child)) in fields.iter().enumerate() {
                    if name.is_empty() || fields[..i].iter().any(|(other, _)| *other == name) {
                        return Err(Error::Malformed("field"));
                    }
                    self.describe(name, child, depth + 1, in_key)?;
                }
            }
            Type::Enum(cases) => {
                limit(cases.len(), self.settings.entries as usize)?;
                if cases.is_empty() {
                    return Err(Error::Malformed("empty enum"));
                }
                for (i, &case) in cases.iter().enumerate() {
                    if case.is_empty() || cases[..i].contains(&case) {
                        return Err(Error::Malformed("enum case"));
                    }
                    self.row(case, "case", "", ("hgl", 1))?;
                    self.bytes.push(0);
                }
            }
            Type::Optional(item) | Type::List(_, item) => {
                self.describe("item", *item, depth + 1, in_key)?
            }
            Type::Set(item) => self.describe("item", *item, depth + 1, true)?,
            Type::Dict(key, value) => {
                self.describe("key", *key, depth + 1, true)?;
                self.describe("value", *value, depth + 1, in_key)?;
            }
            _ => {}
        }
        self.bytes.push(0);
        limit(self.bytes.len(), self.settings.descriptor_bytes as usize)
    }

    /// Return the first incompatible row, or an error for an unreadable
    /// prefix. Comparison stops at the first difference. For an optional,
    /// the diagnostic also looks at its immediate payload row if available.
    pub fn compare(&self, peer: &[u8]) -> Result<Option<Difference>, Error> {
        let max = self.settings.descriptor_bytes;
        limit(peer.len(), max as usize)?;
        let mut local = Reader::new(&self.bytes);
        let mut remote = Reader::new(peer);
        let mut path = Vec::new();
        loop {
            let here = row(&mut local, max)?;
            let there = row(&mut remote, max)?;
            if here != there {
                if let Some((name, ..)) = here.or(there) {
                    path.push(name);
                }
                return Ok(Some(Difference {
                    path: path.join("."),
                    local: describe(here, local, max),
                    remote: describe(there, remote, max),
                }));
            }
            if let Some((field, ..)) = here {
                path.push(field);
            } else {
                path.pop();
                if path.is_empty() {
                    remote.end()?;
                    return Ok(None);
                }
            }
        }
    }
}

type Row<'a> = (&'a str, &'a str, &'a str, &'a str, u32);

fn row<'a>(r: &mut Reader<'a>, max: u32) -> Result<Option<Row<'a>>, Error> {
    match r.u8()? {
        0 => Ok(None),
        1 => Ok(Some((
            r.text(max)?,
            r.text(max)?,
            r.text(max)?,
            r.text(max)?,
            r.u32()?,
        ))),
        _ => Err(Error::Malformed("descriptor")),
    }
}

fn describe(current: Option<Row<'_>>, mut rest: Reader<'_>, max: u32) -> String {
    let Some((field, kind, detail, codec, version)) = current else {
        return "<missing>".into();
    };
    // hgl_std#134 §5. The optional's type is on its item row. An unreadable
    // suffix must not hide a mismatch already found at the field.
    if kind == "optional"
        && detail.is_empty()
        && let Ok(Some(("item", payload, name, ..))) = row(&mut rest, max)
    {
        return format!("{field} optional({payload}({name})) [{codec}/{version}]");
    }
    format!("{field} {kind}({detail}) [{codec}/{version}]")
}
